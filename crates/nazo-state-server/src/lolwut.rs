//! Small, original terminal artworks. Version selection and argument handling
//! follow the command protocol; the generated art belongs to this server.
use crate::{
    resp::{self, Args},
    resp_codec::RespVersion,
};
use std::cell::Cell;

thread_local! { static SEED: Cell<u64> = Cell::new(getrandom::u64().unwrap_or(0x6a09e667f3bcc909)); }
fn random(limit: usize) -> usize {
    SEED.with(|seed| {
        let mut word = seed.get();
        word ^= word << 13;
        word ^= word >> 7;
        word ^= word << 17;
        seed.set(word);
        word as usize % limit.max(1)
    })
}
fn title() -> String {
    format!("Nazo-State ver. {}\n", env!("CARGO_PKG_VERSION"))
}
fn argument(
    args: Args<'_>,
    index: usize,
    default: i64,
    maximum: i64,
) -> Result<usize, &'static str> {
    let value = args
        .get(index)
        .map_or(Ok(default), crate::commands::integer::<i64>)
        .map_err(|_| "-ERR value is not an integer or out of range")?;
    Ok(value.clamp(1, maximum) as usize)
}
pub(crate) fn run(args: Args<'_>, version: RespVersion, out: &mut Vec<u8>) {
    let mut selected = 8u32;
    let mut first = 1;
    if args.len() >= 3 && args.at(1).eq_ignore_ascii_case(b"VERSION") {
        match crate::commands::integer::<i64>(args.at(2)) {
            Ok(value) => selected = value as u32,
            Err(_) => {
                resp::error(out, "-ERR value is not an integer or out of range");
                return;
            }
        }
        first = 3;
    }
    let render = || -> Result<String, &'static str> {
        let mut text = match selected {
            5 => squares(
                argument(args, first, 66, 1000)?,
                argument(args, first + 1, 8, 200)?,
                argument(args, first + 2, 12, 200)?,
            )?,
            6 => skyline(
                argument(args, first, 80, 1000)?,
                argument(args, first + 1, 20, 1000)?,
            ),
            8 => poetry(
                args.get(first)
                    .is_some_and(|language| language.eq_ignore_ascii_case(b"IT")),
            ),
            _ => String::new(),
        };
        text.push_str(&title());
        Ok(text)
    };
    match render() {
        Ok(text) => crate::client::text_reply(out, text.as_bytes(), version),
        Err(message) => resp::error(out, message),
    }
}

struct Canvas {
    width: usize,
    height: usize,
    bits: Vec<u8>,
}
impl Canvas {
    fn new(width: usize, height: usize) -> Result<Self, &'static str> {
        if width / 2 * height.div_ceil(4) * 3 > resp::MAX_BULK / 2 {
            return Err("-ERR artwork exceeds output limit");
        }
        Ok(Self {
            width,
            height,
            bits: vec![0; (width * height).div_ceil(8)],
        })
    }
    fn pixel(&mut self, x: i32, y: i32) {
        if x >= 0 && y >= 0 && (x as usize) < self.width && (y as usize) < self.height {
            let at = y as usize * self.width + x as usize;
            self.bits[at / 8] |= 1 << (at % 8);
        }
    }
    fn at(&self, x: usize, y: usize) -> bool {
        if x >= self.width || y >= self.height {
            return false;
        }
        let at = y * self.width + x;
        self.bits[at / 8] & (1 << (at % 8)) != 0
    }
    fn line(&mut self, from: (i32, i32), to: (i32, i32)) {
        let (mut x, mut y) = from;
        let dx = (to.0 - x).abs();
        let dy = -(to.1 - y).abs();
        let sx = if x < to.0 { 1 } else { -1 };
        let sy = if y < to.1 { 1 } else { -1 };
        let mut error = dx + dy;
        loop {
            self.pixel(x, y);
            if (x, y) == to {
                break;
            }
            let doubled = 2 * error;
            if doubled >= dy {
                error += dy;
                x += sx;
            }
            if doubled <= dx {
                error += dx;
                y += sy;
            }
        }
    }
    fn render(&self) -> String {
        let mut out = String::with_capacity(
            self.width / 2 * self.height.div_ceil(4) * 3 + self.height.div_ceil(4),
        );
        for y in (0..self.height).step_by(4) {
            for x in (0..self.width).step_by(2) {
                let mut pattern = 0u32;
                for (bit, (dx, dy)) in [
                    (0, 0),
                    (0, 1),
                    (0, 2),
                    (1, 0),
                    (1, 1),
                    (1, 2),
                    (0, 3),
                    (1, 3),
                ]
                .into_iter()
                .enumerate()
                {
                    if self.at(x + dx, y + dy) {
                        pattern |= 1 << bit;
                    }
                }
                out.push(char::from_u32(0x2800 + pattern).unwrap());
            }
            out.push('\n');
        }
        out
    }
}
fn squares(columns: usize, across: usize, down: usize) -> Result<String, &'static str> {
    let width = columns * 2;
    let padding = usize::from(width > 4) * 2;
    let side = (width - padding * 2) as f64 / across as f64;
    let height = (side * down as f64) as usize + padding * 2;
    let mut canvas = Canvas::new(width, height)?;
    for row in 0..down {
        for column in 0..across {
            let disorder = if row < 2 {
                0.0
            } else {
                row as f64 / down as f64
            };
            let jitter = || ((random(2001) as f64 - 1000.0) / 1000.0) * disorder;
            let center = (
                (column as f64 + 0.5) * side + padding as f64 + jitter() * side / 3.0,
                (row as f64 + 0.5) * side + padding as f64 + jitter() * side / 3.0,
            );
            let angle = jitter();
            let mut points = [(0, 0); 4];
            for (i, point) in points.iter_mut().enumerate() {
                let phase =
                    std::f64::consts::FRAC_PI_4 + angle + i as f64 * std::f64::consts::FRAC_PI_2;
                *point = (
                    (center.0 + phase.cos() * side / std::f64::consts::SQRT_2).round() as i32,
                    (center.1 + phase.sin() * side / std::f64::consts::SQRT_2).round() as i32,
                );
            }
            for i in 0..4 {
                canvas.line(points[i], points[(i + 1) % 4]);
            }
        }
    }
    let mut out = canvas.render();
    out.push_str("\nSquares drift from an ordered grid.\n");
    Ok(out)
}
fn skyline(columns: usize, rows: usize) -> String {
    let mut pixels = vec![3u8; columns * rows];
    for layer in (0..3).rev() {
        let mut x = 0;
        while x < columns {
            let width = 3 + random((columns / 8).max(3));
            let height = (rows / (layer + 2)).max(1) + random((rows / 2).max(1));
            let top = rows.saturating_sub(height);
            for y in top..rows {
                for px in x..(x + width).min(columns) {
                    let window =
                        layer == 0 && y > top && y % 3 == 0 && px > x && px + 1 < x + width;
                    pixels[y * columns + px] = if window {
                        1 + random(2) as u8
                    } else {
                        layer as u8
                    };
                }
            }
            x = x.saturating_add(width + random(3));
        }
    }
    let palette = [
        "\x1b[0;30;40m \x1b[0m",
        "\x1b[0;90;100m \x1b[0m",
        "\x1b[0;37;47m \x1b[0m",
        "\x1b[0;97;107m \x1b[0m",
    ];
    let mut out = String::with_capacity(columns * rows * 17 + rows + 96);
    for row in pixels.chunks(columns) {
        for pixel in row {
            out.push_str(palette[*pixel as usize]);
        }
        out.push('\n');
    }
    out.push_str("\nA small city at dusk, in four terminal shades.\n");
    out
}
fn poetry(italian: bool) -> String {
    const VERSES: [(&str, &str, u8); 15] = [
        (
            "THE RIVER CARRIES THE MORNING",
            "IL FIUME PORTA IL MATTINO",
            0,
        ),
        (
            "A CLOUD CROSSES AN EMPTY WINDOW",
            "UNA NUVOLA ATTRAVERSA UNA FINESTRA VUOTA",
            0,
        ),
        (
            "THE RAIN LEAVES A SILVER THREAD",
            "LA PIOGGIA LASCIA UN FILO D ARGENTO",
            0,
        ),
        (
            "A LEAF TURNS TOWARD THE SEA",
            "UNA FOGLIA SI VOLGE VERSO IL MARE",
            0,
        ),
        (
            "THE HORIZON KEEPS ITS DISTANCE",
            "L ORIZZONTE MANTIENE LA DISTANZA",
            0,
        ),
        (
            "WE WAIT BETWEEN TWO FOOTSTEPS",
            "ASPETTIAMO FRA DUE PASSI",
            1,
        ),
        (
            "A HAND REMEMBERS THE SHAPE OF LIGHT",
            "UNA MANO RICORDA LA FORMA DELLA LUCE",
            1,
        ),
        (
            "SOMEONE OPENS THE QUIET DOOR",
            "QUALCUNO APRE LA PORTA SILENZIOSA",
            1,
        ),
        (
            "OUR WORDS FIND ANOTHER SHORE",
            "LE NOSTRE PAROLE TROVANO UN ALTRA RIVA",
            1,
        ),
        (
            "THE LAST TRAIN BECOMES A MEMORY",
            "L ULTIMO TRENO DIVENTA UN RICORDO",
            1,
        ),
        (
            "EACH BEGINNING LEAVES A SPACE",
            "OGNI INIZIO LASCIA UNO SPAZIO",
            2,
        ),
        ("WHAT MOVES ALSO RETURNS", "CIO CHE SI MUOVE RITORNA", 2),
        (
            "SILENCE HOLDS THE NEXT QUESTION",
            "IL SILENZIO CUSTODISCE LA PROSSIMA DOMANDA",
            2,
        ),
        (
            "THE PATH CONTINUES THROUGH US",
            "IL SENTIERO CONTINUA ATTRAVERSO DI NOI",
            2,
        ),
        (
            "A SMALL CHANGE REARRANGES THE SKY",
            "UN PICCOLO CAMBIAMENTO RIORDINA IL CIELO",
            2,
        ),
    ];
    let mut available: Vec<usize> = (0..VERSES.len()).collect();
    let mut last = 3;
    let mut out = String::new();
    for _ in 0..10 {
        let choices: Vec<_> = available
            .iter()
            .enumerate()
            .filter(|(_, index)| VERSES[**index].2 != last)
            .map(|(position, _)| position)
            .collect();
        if choices.is_empty() {
            break;
        }
        let index = available.remove(choices[random(choices.len())]);
        let verse = VERSES[index];
        last = verse.2;
        out.push_str(if italian { verse.1 } else { verse.0 });
        out.push('\n');
    }
    out.push_str("\nTen original fragments, selected without repetition from nature, memory, and motion.\nUse: LOLWUT IT for Italian.\n");
    out
}
