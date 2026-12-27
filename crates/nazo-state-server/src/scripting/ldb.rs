//! Bounded line debugger for the authenticated plaintext EVAL connection.
//! This is a private host hook, never the Lua debug standard library.
use crate::resp::{self, Decoder, Frame};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    io::{self, Read, Write},
    net::TcpStream,
    rc::Rc,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub(crate) enum Mode {
    #[default]
    Off,
    Discard,
    Sync,
}

thread_local! {
    static CURRENT: RefCell<Option<Rc<Driver>>> = const { RefCell::new(None) };
}

pub(crate) struct Session {
    previous: Option<Rc<Driver>>,
    driver: Rc<Driver>,
}

pub(super) enum Inspect<'a> {
    Print(Option<&'a [u8]>),
    Trace(&'a Driver, i32),
    Eval(&'a [Vec<u8>]),
    Redis(&'a [Vec<u8>]),
}

pub(super) struct Driver {
    socket: TcpStream,
    mode: Mode,
    source: Vec<String>,
    deadline: Instant,
    stepping: Cell<bool>,
    armed: Cell<bool>,
    skip_entry: Cell<Option<i32>>,
    current_line: Cell<i32>,
    forced_break: Cell<bool>,
    inspecting: Cell<bool>,
    logs: RefCell<Vec<String>>,
    seen: Cell<bool>,
    aborted: Cell<bool>,
    breaks: RefCell<BTreeSet<i32>>,
}

impl Session {
    pub(crate) fn start(socket: TcpStream, mode: Mode, source: &[u8]) -> io::Result<Self> {
        if source.len() > super::vm::MAX_SOURCE {
            return Err(io::Error::other("script debugger source exceeds limit"));
        }
        let source = String::from_utf8_lossy(source)
            .lines()
            .map(ToOwned::to_owned)
            .collect();
        let driver = Rc::new(Driver {
            socket,
            mode,
            source,
            deadline: Instant::now() + Duration::from_secs(30),
            stepping: Cell::new(true),
            armed: Cell::new(false),
            skip_entry: Cell::new(None),
            current_line: Cell::new(1),
            forced_break: Cell::new(false),
            inspecting: Cell::new(false),
            logs: RefCell::default(),
            seen: Cell::new(false),
            aborted: Cell::new(false),
            breaks: RefCell::default(),
        });
        let previous = CURRENT.with(|slot| slot.replace(Some(driver.clone())));
        Ok(Self { previous, driver })
    }

    pub(crate) fn close_after_reply(&self) -> bool {
        self.driver.seen.get()
    }

    pub(crate) fn finish(&self) -> io::Result<()> {
        if self.driver.seen.get() {
            self.driver.flush(&["<endsession>"])?;
        }
        Ok(())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        CURRENT.with(|slot| slot.replace(self.previous.take()));
    }
}

pub(super) fn current() -> Option<Rc<Driver>> {
    CURRENT.with(|slot| slot.borrow().clone())
}

pub(crate) fn discard_writes() -> bool {
    CURRENT.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|driver| driver.mode == Mode::Discard)
    })
}

impl Driver {
    pub(super) fn breakpoint(&self) -> bool {
        self.forced_break.set(true);
        true
    }

    pub(super) fn debug_values(
        &self,
        raw: omnilua::Variadic<omnilua::Value>,
    ) -> omnilua::Result<()> {
        use omnilua::Value;
        let mut logs = self.logs.borrow_mut();
        if logs.len() == 32 {
            return Ok(());
        }
        let mut values = Vec::new();
        for arg in raw.into_vec().into_iter().take(16) {
            values.push(match arg {
                Value::Nil => "nil".into(),
                Value::Boolean(v) => v.to_string(),
                Value::Integer(v) => v.to_string(),
                Value::Number(v) => v.to_string(),
                Value::String(v) => {
                    let bytes = v.as_bytes()?;
                    let escaped: String = bytes
                        .into_iter()
                        .take(128)
                        .flat_map(std::ascii::escape_default)
                        .map(char::from)
                        .collect();
                    format!("\"{escaped}\"")
                }
                Value::Table(_) => "<table>".into(),
                Value::Function(_) => "<function>".into(),
                _ => "<value unavailable>".into(),
            });
        }
        let line = self.current_line.get();
        logs.push(format!("<debug> line {line}: {}", values.join(", ")));
        Ok(())
    }

    pub(super) fn aborted(&self) -> bool {
        self.aborted.get()
    }

    pub(super) fn entry(
        &self,
        inspect: impl FnMut(Inspect<'_>) -> Vec<String>,
        cancelled: impl Fn() -> bool,
    ) -> bool {
        let line = self
            .source
            .iter()
            .position(|line| {
                let text = line.trim();
                !text.is_empty() && !text.starts_with("--") && !text.starts_with("#!")
            })
            .and_then(|index| i32::try_from(index + 1).ok())
            .unwrap_or(1);
        self.armed.set(true);
        let result = self.pause(line, inspect, cancelled);
        self.skip_entry.set(Some(line));
        result
    }

    pub(super) fn pause(
        &self,
        line: i32,
        mut inspect: impl FnMut(Inspect<'_>) -> Vec<String>,
        cancelled: impl Fn() -> bool,
    ) -> bool {
        if self.aborted.get() {
            return false;
        }
        self.current_line.set(line);
        if self.inspecting.get() || !self.armed.get() || self.skip_entry.take() == Some(line) {
            return true;
        }
        let breakpoint = self.breaks.borrow().contains(&line);
        let forced = self.forced_break.replace(false);
        if !self.stepping.get() && !breakpoint && !forced {
            return true;
        }
        self.seen.set(true);
        let why = if forced {
            "redis.breakpoint() called"
        } else if breakpoint {
            "breakpoint"
        } else {
            "step over"
        };
        if self.interact(line, why, &mut inspect, &cancelled).is_err() {
            self.aborted.set(true);
        }
        !self.aborted.get()
    }

    fn interact(
        &self,
        line: i32,
        why: &str,
        inspect: &mut impl FnMut(Inspect<'_>) -> Vec<String>,
        cancelled: &impl Fn() -> bool,
    ) -> io::Result<()> {
        let line_label = format!("* Stopped at {line}, stop reason = {why}");
        let source = self.source_line(line, line);
        self.flush(&[&line_label, &source])?;
        let pause_until = self.deadline.min(Instant::now() + Duration::from_secs(10));
        for _ in 0..256 {
            let args = self.command(pause_until, cancelled)?;
            let verb = args.first().map(Vec::as_slice).unwrap_or_default();
            let is = |v: &[u8]| verb.eq_ignore_ascii_case(v);
            if is(b"step") || is(b"s") || is(b"next") || is(b"n") {
                self.stepping.set(true);
                return Ok(());
            }
            if is(b"continue") || is(b"c") {
                self.stepping.set(false);
                return Ok(());
            }
            if is(b"abort") || is(b"a") {
                return Err(io::Error::other("debugger aborted"));
            }
            if is(b"help") || is(b"h") {
                self.frame(&[
                    "step, next, continue, break, list, whole, print, trace, eval, redis, abort",
                ])?;
            } else if is(b"print") || is(b"p") {
                let values = inspect(Inspect::Print(args.get(1).map(Vec::as_slice)));
                let refs: Vec<_> = values.iter().map(String::as_str).collect();
                self.frame(&refs)?;
            } else if (is(b"eval") || is(b"e") || is(b"redis") || is(b"r")) && args.len() > 1 {
                let request = if is(b"eval") || is(b"e") {
                    Inspect::Eval(&args[1..])
                } else {
                    Inspect::Redis(&args[1..])
                };
                self.inspecting.set(true);
                let values = inspect(request);
                self.inspecting.set(false);
                let refs: Vec<_> = values.iter().map(String::as_str).collect();
                self.flush(&refs)?;
            } else if is(b"trace") || is(b"t") {
                let values = inspect(Inspect::Trace(self, line));
                let refs: Vec<_> = values.iter().map(String::as_str).collect();
                self.frame(&refs)?;
            } else if is(b"list") || is(b"l") || is(b"whole") || is(b"w") {
                let center = args.get(1).and_then(|v| number(v)).unwrap_or(line);
                let radius = args
                    .get(2)
                    .and_then(|v| number(v))
                    .unwrap_or(5)
                    .clamp(0, 32);
                let length = i32::try_from(self.source.len()).unwrap_or(i32::MAX);
                let (first, last) = if is(b"whole") || is(b"w") {
                    (1, length.min(128))
                } else {
                    (
                        center.saturating_sub(radius).max(1),
                        center.saturating_add(radius).min(length),
                    )
                };
                let rows: Vec<_> = (first..=last)
                    .map(|row| self.source_line(row, line))
                    .collect();
                let refs: Vec<_> = rows.iter().map(String::as_str).collect();
                self.frame(&refs)?;
            } else if is(b"break") || is(b"b") {
                let mut points = self.breaks.borrow_mut();
                if let Some(num) = args.get(1).and_then(|v| number(v)) {
                    if num == 0 {
                        points.clear();
                    } else if num < 0 {
                        points.remove(&num.saturating_abs());
                    } else if usize::try_from(num).is_ok_and(|n| n <= self.source.len())
                        && points.len() < 64
                    {
                        points.insert(num);
                    }
                }
                let list = if points.is_empty() {
                    "No breakpoints.".into()
                } else {
                    format!("Breakpoints: {points:?}")
                };
                self.frame(&[&list])?;
            } else {
                self.frame(&["Unsupported debugger command"])?;
            }
        }
        Err(io::Error::other("debugger command limit exceeded"))
    }

    fn source_line(&self, n: i32, current: i32) -> String {
        let line = n
            .checked_sub(1)
            .and_then(|v| usize::try_from(v).ok())
            .and_then(|index| self.source.get(index))
            .map(String::as_str)
            .unwrap_or("");
        let pointer = match (n == current, self.breaks.borrow().contains(&n)) {
            (true, true) => "->#",
            (true, false) => "-> ",
            (false, true) => "  #",
            (false, false) => "   ",
        };
        // A simple-string trace must not emit a second RESP line.
        let line: String = line
            .chars()
            .take(256)
            .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
            .collect();
        format!("{pointer}{n:<3} {line}")
    }

    fn flush(&self, lines: &[&str]) -> io::Result<()> {
        let logs = std::mem::take(&mut *self.logs.borrow_mut());
        let mut refs: Vec<_> = logs.iter().map(String::as_str).collect();
        refs.extend_from_slice(lines);
        self.frame(&refs)
    }

    fn frame(&self, lines: &[&str]) -> io::Result<()> {
        let mut out = Vec::new();
        resp::array(&mut out, lines.len());
        for line in lines {
            if line.contains(['\r', '\n']) {
                let clean = line.replace(['\r', '\n'], " ");
                resp::simple(&mut out, &clean);
            } else {
                resp::simple(&mut out, line);
            }
        }
        let mut socket = &self.socket;
        let mut pending = out.as_slice();
        while !pending.is_empty() {
            match socket.write(pending) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(n) => pending = &pending[n..],
                Err(e)
                    if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < self.deadline =>
                {
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    fn command(&self, until: Instant, cancelled: &impl Fn() -> bool) -> io::Result<Vec<Vec<u8>>> {
        let mut parser = Decoder::default();
        let mut input = Vec::new();
        let mut socket = &self.socket;
        // Avoid reading ahead into the ordinary RESP stream after continue.
        let mut byte = [0u8];
        while Instant::now() < until && input.len() < 4096 && !cancelled() {
            match socket.read(&mut byte) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(_) => {
                    input.push(byte[0]);
                    match parser.parse(&input).map_err(io::Error::other)? {
                        Some(Frame::Inline(_)) => {
                            return Ok(parser
                                .inline_command()
                                .tail(0)
                                .map(<[u8]>::to_vec)
                                .collect());
                        }
                        Some(Frame::Command(_)) => {
                            return Ok(parser
                                .command(&input)
                                .tail(0)
                                .map(<[u8]>::to_vec)
                                .collect());
                        }
                        Some(Frame::EmptyLine(_)) => return Ok(Vec::new()),
                        None => {}
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Err(io::ErrorKind::TimedOut.into())
    }
}

fn number(raw: &[u8]) -> Option<i32> {
    std::str::from_utf8(raw).ok()?.parse().ok()
}

/// The debugger reads scalars without invoking Lua methods, coercion or user
/// callbacks. Hold no VM value across a debugger I/O wait.
pub(super) fn local_values(
    state: &mut lua_vm::state::LuaState,
    name: Option<&[u8]>,
) -> Vec<String> {
    use lua_types::value::LuaValue;
    fn render(value: LuaValue) -> String {
        match value {
            LuaValue::Nil => "nil".into(),
            LuaValue::Bool(v) => v.to_string(),
            LuaValue::Int(v) => v.to_string(),
            LuaValue::Float(v) => v.to_string(),
            LuaValue::Str(v) => {
                let mut result = String::from("\"");
                for ch in
                    v.0.as_bytes()
                        .iter()
                        .take(128)
                        .copied()
                        .flat_map(std::ascii::escape_default)
                {
                    result.push(char::from(ch));
                }
                result.push('"');
                result
            }
            LuaValue::Table(_) => "<table>".into(),
            LuaValue::Function(_) => "<function>".into(),
            _ => "<value unavailable>".into(),
        }
    }
    let mut values = Vec::new();
    for level in 0..if name.is_some() { 8 } else { 1 } {
        let mut frame = lua_vm::debug::LuaDebug::default();
        if !lua_vm::debug::get_stack(state, level, &mut frame) {
            break;
        }
        for index in 1..=64 {
            let Some(local) = lua_vm::debug::get_local(state, Some(&frame), index) else {
                break;
            };
            let value = state.pop();
            if Some(local.as_slice()) == name {
                return vec![format!("<value> {}", render(value))];
            }
            if name.is_none() && local.first() != Some(&b'(') {
                let name = String::from_utf8_lossy(&local);
                values.push(format!("<value> {name} = {}", render(value)));
            }
        }
    }
    if values.is_empty() {
        values.push(
            if name.is_some() {
                "No such variable."
            } else {
                "No local variables in the current context."
            }
            .into(),
        );
    }
    values
}

// LDB expressions run in a separate call frame of the same bounded VM.
// No host privileges or module loaders are installed for debugger input.
fn eval_source(parts: &[Vec<u8>]) -> Vec<u8> {
    parts.join(&b' ')
}

fn quoted(raw: &[u8]) -> String {
    let escaped: String = raw
        .iter()
        .copied()
        .flat_map(std::ascii::escape_default)
        .map(char::from)
        .collect();
    format!("\"{escaped}\"")
}

fn redis_source(args: &[Vec<u8>]) -> String {
    use std::fmt::Write as _;
    let mut code = String::from("return redis.call(");
    for (index, arg) in args.iter().enumerate() {
        if index != 0 {
            code.push(',');
        }
        code.push('"');
        for byte in arg {
            let _ = write!(code, "\\{:03}", byte);
        }
        code.push('"');
    }
    code.push(')');
    code
}

fn bounded_error(error: impl std::fmt::Display) -> String {
    let msg: String = error
        .to_string()
        .chars()
        .take(256)
        .map(|ch| if ch == '\r' || ch == '\n' { ' ' } else { ch })
        .collect();
    format!("<error> {msg}")
}

fn render_high(value: omnilua::Value) -> omnilua::Result<String> {
    use omnilua::Value::*;
    Ok(match value {
        Nil => "nil".into(),
        Boolean(v) => v.to_string(),
        Integer(v) => v.to_string(),
        Number(v) => v.to_string(),
        String(v) => quoted(&v.as_bytes()?.into_iter().take(128).collect::<Vec<_>>()),
        Table(v) => {
            if let omnilua::Value::String(s) = v.raw_get::<_, omnilua::Value>("ok")? {
                let mut bytes = vec![b'+'];
                bytes.extend(s.as_bytes()?.into_iter().take(128));
                quoted(&bytes)
            } else {
                "<table>".into()
            }
        }
        _ => "<value unavailable>".into(),
    })
}

pub(super) fn inspect_entry(lua: &omnilua::Lua, request: Inspect<'_>) -> Vec<String> {
    match request {
        Inspect::Trace(driver, line) => {
            vec!["In top level:".into(), driver.source_line(line, line)]
        }
        Inspect::Print(name) => {
            vec![
                if name.is_some() {
                    "No such variable."
                } else {
                    "No local variables in the current context."
                }
                .into(),
            ]
        }
        Inspect::Eval(parts) => {
            let code = eval_source(parts);
            let expr = [b"return ".as_slice(), code.as_slice()].concat();
            let loaded = lua
                .load(expr)
                .set_name("@ldb_eval")
                .into_function()
                .or_else(|_| lua.load(code).set_name("@ldb_eval").into_function());
            vec![
                loaded
                    .and_then(|f| f.call::<_, omnilua::Value>(()))
                    .and_then(render_high)
                    .map(|s| format!("<retval> {s}"))
                    .unwrap_or_else(bounded_error),
            ]
        }
        Inspect::Redis(args) => {
            let code = redis_source(args);
            let mut lines = vec![format!(
                "<redis> {}",
                String::from_utf8_lossy(&eval_source(args))
            )];
            lines.push(
                lua.load(code)
                    .set_name("@ldb_redis")
                    .eval::<omnilua::Value>()
                    .and_then(render_high)
                    .map(|s| format!("<reply> {s}"))
                    .unwrap_or_else(bounded_error),
            );
            lines
        }
    }
}

pub(super) fn inspect_running(
    state: &mut lua_vm::state::LuaState,
    request: Inspect<'_>,
) -> Vec<String> {
    use lua_types::{status::LuaStatus, value::LuaValue};
    use lua_vm::api;
    fn chunk(
        state: &mut lua_vm::state::LuaState,
        code: Vec<u8>,
        label: &[u8],
    ) -> Result<LuaStatus, lua_types::LuaError> {
        let mut code = Some(code);
        api::load(
            state,
            Box::new(move |_| Ok(code.take())),
            Some(label),
            Some(b"t"),
        )
    }
    let top = api::get_top(state);
    let mut lines = Vec::new();
    let (load, label) = match request {
        Inspect::Print(name) => return local_values(state, name),
        Inspect::Trace(driver, line) => return stack_frames(state, driver, line),
        Inspect::Eval(parts) => {
            let code = eval_source(parts);
            let expr = [b"return ".as_slice(), code.as_slice()].concat();
            let res = chunk(state, expr, b"@ldb_eval");
            let res = if matches!(res, Ok(LuaStatus::Ok)) {
                res
            } else {
                if let Err(error) = api::set_top(state, top) {
                    return vec![bounded_error(error)];
                }
                chunk(state, code, b"@ldb_eval")
            };
            (res, "retval")
        }
        Inspect::Redis(args) => {
            lines.push(format!(
                "<redis> {}",
                String::from_utf8_lossy(&eval_source(args))
            ));
            (
                chunk(state, redis_source(args).into_bytes(), b"@ldb_redis"),
                "reply",
            )
        }
    };
    let result = (|| -> Result<String, String> {
        if !matches!(load, Ok(LuaStatus::Ok)) {
            return Err(match load {
                Err(error) => vm_error(error),
                _ => "<error> invalid Lua expression".into(),
            });
        }
        // The host line hook temporarily disables VM hooks. Restore only the
        // sandbox count hook for this nested call, never interactive callbacks.
        // The previous line hook and frame are restored before resuming.
        const COUNT_HOOK: u8 = 1 << 3;
        let hook_mask = state.hook_mask();
        if hook_mask & COUNT_HOOK == 0 {
            return Err("<error> debugger instruction budget unavailable".into());
        }
        let allowhook = state.allowhook;
        let old_pc = state.old_pc();
        state.set_hook_mask(COUNT_HOOK);
        state.allowhook = true;
        let called = api::pcall_k(state, 0, 1, 0, 0, None);
        state.allowhook = allowhook;
        state.set_hook_mask(hook_mask);
        state.set_old_pc(old_pc);
        called.map_err(vm_error)?;
        let render = match state.peek_top() {
            LuaValue::Nil => "nil".into(),
            LuaValue::Bool(v) => v.to_string(),
            LuaValue::Int(v) => v.to_string(),
            LuaValue::Float(v) => v.to_string(),
            LuaValue::Str(v) => quoted(&v.0.as_bytes()[..v.0.as_bytes().len().min(128)]),
            LuaValue::Table(_) if label == "reply" => {
                api::get_field(state, -1, b"ok").map_err(bounded_error)?;
                match state.peek_top() {
                    LuaValue::Str(v) => {
                        let body: String = String::from_utf8_lossy(v.0.as_bytes())
                            .chars()
                            .take(128)
                            .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
                            .collect();
                        quoted(format!("+{body}").as_bytes())
                    }
                    _ => "<table>".into(),
                }
            }
            LuaValue::Table(_) => "<table>".into(),
            _ => "<value unavailable>".into(),
        };
        Ok(format!("<{label}> {render}"))
    })();
    if let Err(error) = api::set_top(state, top) {
        lines.push(bounded_error(error));
    } else {
        lines.push(result.unwrap_or_else(|error| error));
    }
    lines
}

fn vm_error(error: lua_types::LuaError) -> String {
    use lua_types::{LuaError, value::LuaValue};
    match error {
        LuaError::Runtime(LuaValue::Str(v)) | LuaError::Syntax(LuaValue::Str(v)) => {
            bounded_error(String::from_utf8_lossy(v.0.as_bytes()))
        }
        LuaError::RuntimeMsg(message) | LuaError::SyntaxMsg(message) => {
            bounded_error(String::from_utf8_lossy(&message))
        }
        LuaError::Memory => "<error> Lua memory limit reached".into(),
        _ => "<error> Lua debug command failed".into(),
    }
}

fn stack_frames(state: &mut lua_vm::state::LuaState, driver: &Driver, current: i32) -> Vec<String> {
    use lua_vm::debug::{LuaDebug, get_info, get_stack};
    let mut output = Vec::new();
    for level in 0..32 {
        let mut debug = LuaDebug::default();
        if !get_stack(state, level, &mut debug) {
            break;
        }
        if !get_info(state, b"Snl", &mut debug)
            || !debug
                .source
                .as_deref()
                .is_some_and(|source| source.ends_with(b"user_script"))
        {
            continue;
        }
        let name = debug
            .name
            .as_deref()
            .map_or("top level".into(), String::from_utf8_lossy);
        let prefix = if output.is_empty() { "In" } else { "From" };
        output.push(format!("{prefix} {name}:"));
        output.push(driver.source_line(debug.currentline, current));
    }
    if output.is_empty() {
        output.push("<error> Can't retrieve Lua stack.".into());
    }
    output
}
