extern crate self as nazo_state;
pub const MAX_READ_KEYS: usize = 64;
pub const MAX_WRITE_KEYS: usize = 64;
mod limits { include!("limits.rs"); }
#[allow(dead_code)] mod resp { include!("resp.rs"); }
fn main(){
 let v=vec![0xb4_u8;512*1024];
 let mut out=Vec::new();
 resp::bulk_array(&mut out,&[Some(&v),Some(&v),Some(&v),Some(&v)]);
 println!("wire_bytes={} capacity={} slack={}",out.len(),out.capacity(),out.capacity()-out.len());
 std::fs::write(std::env::args_os().nth(1).unwrap(),out).unwrap();
}
