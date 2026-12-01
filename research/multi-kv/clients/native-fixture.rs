use nazo_state::DurableStore;

fn main() -> std::io::Result<()> {
    let path = std::env::args_os().nth(1).expect("fixture directory");
    let db = DurableStore::<Vec<u8>, Vec<u8>>::open(path)?;
    db.insert(b"big-native".to_vec(), vec![0xa7; 512 * 1024 + 1])?;
    db.insert(b"small".to_vec(), b"valid".to_vec())?;
    Ok(())
}

