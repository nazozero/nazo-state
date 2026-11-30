use std::io::{self, BufRead};
fn main() {
    for line in io::stdin().lock().lines() {
        let line = line.unwrap();
        let fields: Vec<_> = line.splitn(3, '\t').collect();
        assert_eq!(fields.len(), 3);
        let version = semver::Version::parse(fields[1]).unwrap();
        let requirement = semver::VersionReq::parse(fields[2]).unwrap();
        println!("{}\t{}", fields[0], requirement.matches(&version));
    }
}
