// Minimal release consumer, runtime input, checked visible output, actual linked ELF.
#[cfg(static_two)]
use nazo_state::Change;
use nazo_state::Store;
fn main() {
    let n: usize = std::env::args().nth(1).unwrap_or_else(||"2".into()).parse().unwrap();
    let db = Store::<usize,usize>::with_shards(128,16);
    #[cfg(ordinary)]
    {
        db.insert(n,n+1);
        println!("{}",db.read(&n,|v|v.copied().unwrap()));
    }
    #[cfg(static_two)]
    {
        let k = [n,n+1];
        db.transaction(k, |_| (k.map(|v|Change::set(v+1)),())).unwrap();
        let count = db.transaction(k, |xs| ([Change::Delete,Change::Delete],xs.iter().filter(|v|v.is_some()).count())).unwrap();
        println!("{count}");
    }
    #[cfg(dynamic_api)]
    {
        let pairs = (0..n).map(|k|(k,k+1)).collect();
        db.replace_many_owned(pairs).unwrap();
        let count = db.remove_many_owned((0..n).collect()).unwrap();
        println!("{count}");
    }
}
