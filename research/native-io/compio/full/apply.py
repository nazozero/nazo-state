"""Apply the end-to-end completion runtime to an isolated Nazo-State #150 checkout."""
import argparse
import json
import shutil
from pathlib import Path


def apply(tree, compio):
    tree, compio = Path(tree), Path(compio).resolve()
    crate = tree / "crates/nazo-state-server"
    src = crate / "src"
    manifest = crate / "Cargo.toml"
    deps = []
    for name, feats in (("compio-buf", []), ("compio-driver", ["polling", "io-uring"]),
                        ("compio-io", []), ("compio-net", []), ("compio-runtime", ["time"])):
        deps.append(f'{name} = {{ path = {json.dumps((compio/name).as_posix())}, default-features = false, features = {json.dumps(feats)} }}')
    deps += ['flume = { version = "0.12", default-features = false, features = ["async"] }', 'socket2 = "0.6"']
    manifest.write_text(manifest.read_text().replace("[dependencies]", "[dependencies]\n" + "\n".join(deps)))
    source = (src / "main.rs").read_text()
    source = source.replace("mod collect;", "mod collect;\nmod compio_full;")
    source = source.replace("struct Connection {\n    socket: TcpStream,", "struct Connection<S = TcpStream> {\n    socket: S,")
    a = source.index("        Ok(Self {\n            socket,\n")
    b = source.index("\n    fn ready_work(", a)
    init = source[a:b].replace("Ok(Self {", "Self {").replace("        })", "        }")
    source = source[:a] + "        Ok(Self::from_socket(socket))\n    }\n" + source[b:]
    a = source.index("    fn protocol_error(")
    b = source.index("    fn flush(", a)
    error_method = source[a:b]
    source = source[:a] + source[b:]
    a = source.index("        // Reclaim consumed pipeline")
    b = source.index("    fn read_group_tail(", a)
    receive_size = source[a:b].replace("return Ok(false);", "return None;").replace("self.read_available(end - len)", "Some(end - len)")
    source = source[:a] + "        match self.receive_size() {\n            Some(n) => self.read_available(n),\n            None => Ok(false),\n        }\n    }\n\n" + source[b:]
    a = source.index("        self.buffered = false;\n        let eof = self.closing;")
    b = source.index("        self.flush()?;\n        Ok(!self.closing", a)
    execute = source[a:b]
    # The native monomorphization retains synchronous borrowed scatter/gather.
    # The completion monomorphization owns every output byte before submission.
    execute = execute.replace("if !E::MAY_BLOCK\n", "if let Some(socket) = direct_socket(&self.socket)\n                                    && !E::MAY_BLOCK\n")
    execute = execute.replace("send_large_bulk(&self.socket,", "send_large_bulk(socket,").replace("send_large_array(&self.socket,", "send_large_array(socket,")
    source = source[:a] + "        if self.execute(db, |s| Some(s))? { return Ok(true); }\n" + source[b:]
    marker = "\nfn main() -> Result<"
    generic = ("\nimpl<S> Connection<S> {\n    fn from_socket(socket: S) -> Self {\n" + init +
               "\n    fn receive_size(&mut self) -> Option<usize> {\n" + receive_size + error_method +
               "    fn execute<E: Engine>(&mut self, db: &E, direct_socket: impl for<'a> Fn(&'a S) -> Option<&'a TcpStream>) -> io::Result<bool> {\n" +
               execute + "        Ok(false)\n    }\n}\n")
    source = source.replace(marker, generic + marker)
    a = source.index(marker)
    b = source.index("\n#[cfg(test)]", a)
    cli = source[a:b].replace("admission::serve(", "compio_full::serve(").replace("reactor::serve(", "compio_full::serve(")
    (src / "main.rs").write_text(source[:a] + cli + source[b:])
    for file, trait in (("unix.rs", "std::os::fd::AsRawFd"), ("portable.rs", "std::os::windows::io::AsRawSocket")):
        path = src / "native_io" / file
        contents = path.read_text()
        path.write_text(contents.replace("fn bytes_available(socket: &TcpStream)", f"fn bytes_available(socket: &impl {trait})"))
    for file in ("compio_full.rs", "compio_owners.rs"):
        shutil.copyfile(Path(__file__).with_name(file), src / file)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tree", type=Path)
    parser.add_argument("compio", type=Path)
    args = parser.parse_args()
    apply(args.tree, args.compio)
