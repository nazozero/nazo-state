"""Hand the existing observation to the same engine execution. No dispatch changes."""
from pathlib import Path
import sys
root=Path(sys.argv[1])/'crates/nazo-state-server/src'
def rewrite(name,*changes):
    path=root/name
    v=path.read_text()
    for a,b in changes:
        assert v.count(a)==1,(path,a)
        v=v.replace(a,b)
    path.write_bytes(v.encode())
rewrite('diagnostics.rs',
    ('fn location(self, database: u64, script: bool) -> Self {','fn location(&self, database: u64, script: bool) {'),
    ('        self\n    }\n    #[inline]\n    pub(crate) fn finish','    }\n    #[inline]\n    pub(crate) fn finish'))
rewrite('search_cluster.rs',('Probe::start(args).location(0, false);','Probe::start(args);\n                observation.location(0, false);'))
rewrite('timeseries_cluster.rs',('Probe::start(args).location(task.database, false);','Probe::start(args);\n                observation.location(task.database, false);'))
rewrite('engine.rs',
    ('execute_with_reply(db, args, out, version, |out, reply| match reply {','''execute_with_reply(db, args, out, version, buffered_reply(version))
}

pub(crate) fn buffered_reply(version: RespVersion) -> impl FnOnce(&mut Vec<u8>, ReadReply<'_>) {
    move |out, reply| match reply {'''),
    ('    })\n}\n\npub enum ReadReply','    }\n}\n\npub enum ReadReply'),
    ('''    let observation = crate::diagnostics::Probe::start(args)
        .location(db.replication_database(), db.script_mode());''','''    let observation = crate::diagnostics::Probe::start(args);
    let start = out.len();
    let result = execute_observed(db, args, &observation, out, version, emit);
    observation.finish(args, out.get(start..).unwrap_or_default(), 0);
    result
}

// TCP and embedded dispatch own this command's probe through reply handling.
// Independent executions (including nested commands) still enter above.
pub(crate) fn execute_observed<E: Engine>(
    db: &E,
    args: Args<'_>,
    observation: &crate::diagnostics::Probe,
    out: &mut Vec<u8>,
    version: RespVersion,
    emit: impl FnOnce(&mut Vec<u8>, ReadReply<'_>),
) -> io::Result<bool> {
    observation.location(db.replication_database(), db.script_mode());'''),
    ('    observation.finish(args, out.get(start..).unwrap_or_default(), 0);\n    result\n}\n\nfn execute_inner','    result\n}\n\nfn execute_inner'))
rewrite('lib.rs',('ReadReply, execute_with_reply};','ReadReply, execute_observed};'),
    ('execute_with_reply(&database, args, &mut self.tx, version, |out, reply| {','''let encode = |out: &mut Vec<u8>, reply: ReadReply<'_>| {'''),
    ('                        })\n                    }\n                };\n                let quit = match execution', '''                        };
                        execute_observed(&database, args, &observation, &mut self.tx, version, encode)
                    }
                };
                let quit = match execution'''))
rewrite('embedded.rs',('''        *closed = engine::execute_version(&named, args, &mut out, session.version)?;''','''        *closed = engine::execute_observed(
            &named,
            args,
            &observation,
            &mut out,
            session.version,
            engine::buffered_reply(session.version),
        )?;'''))
