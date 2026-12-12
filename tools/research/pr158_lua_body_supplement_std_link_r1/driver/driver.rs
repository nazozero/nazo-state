// Separate diagnostic binary. The original 1377 driver remains byte-for-byte frozen.
#[allow(dead_code)]
#[path = "frozen-driver.rs"]
mod frozen;
fn main() -> std::io::Result<()> {
    frozen::supplement::supplement_main()
}
