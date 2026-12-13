"""Candidate from f20c5f22. Restrict changed extents to permanent rows with a known owner."""
from pathlib import Path
import sys
d=Path(sys.argv[1])/'src/byte_memory'
def replace(name,before,after):
    p=d/name
    s=p.read_text()
    assert s.count(before)==1,(p,before)
    p.write_text(s.replace(before,after))

replace('mod.rs','''                    && row.value.len() == value.as_ref().len()
                    && (expires_at.is_none() || row.access.is_none())
                    && !Self::search_metadata_key(key)''','''                    && (expires_at.is_none() || row.access.is_none())
                    && !Self::search_metadata_key(key)
                    && (row.value.len() == value.as_ref().len()
                        || (expires_at.is_none() && guard.reusable_compact(i, value.as_ref().len())))''')
replace('mod.rs','''                    guard.replace_compact(i, key, value.as_ref(), word);''','''                    let old = row.value.len();
                    guard.replace_compact(i, key, value.as_ref(), old, word);''')

replace('usage.rs','''    pub(super) fn replace_compact(mut self, i: usize, key: &[u8], value: &[u8], word: Option<u32>) {''','''    pub(super) fn replace_compact(mut self, i: usize, key: &[u8], value: &[u8], old: usize, word: Option<u32>) {''')
replace('usage.rs','''        self.guard.value_mut(bucket).copy_from_slice(value);''','''        if value.len() == old {
            self.guard.value_mut(bucket).copy_from_slice(value);
        } else {
            self.guard.resize_compact(i, old, value);
            self.totals.resize(old, value.len());
        }''')
replace('table.rs','''    pub(super) fn value_mut(&mut self, bucket: Bucket) -> &mut [u8] {''','''    pub(super) fn reusable_compact(&self, i: usize, len: usize) -> bool {
        self.short.reusable(i, len)
    }
    pub(super) fn resize_compact(&mut self, i: usize, old: usize, v: &[u8]) {
        self.short.resize_resident(i, old, v);
    }
    pub(super) fn value_mut(&mut self, bucket: Bucket) -> &mut [u8] {''')
replace('table/compact.rs','''            row.body.overwrite(v);
            self.allocated.payload = self.allocated.payload - old + v.len();''','''            row.resize_resident(old, v, &mut self.allocated);''')
replace('table/compact.rs','''impl<B: Body> Item<B> {''','''impl<B: Body> Item<B> {
    // A wide row can use either its key tail or a fixed box. The bank's
    // nominal width alone cannot prove that this specific owner fits.
    fn resize_resident(&mut self, old: usize, v: &[u8], allocated: &mut super::Footprint) {
        debug_assert!(self.body.reusable(v.len()));
        debug_assert_eq!(self.body.value().len(), old);
        self.body.overwrite(v);
        allocated.payload = allocated.payload - old + v.len();
    }''')
replace('table/compact.rs','''    pub(super) fn value_mut(&mut self, index: usize) -> &mut [u8] {''','''    pub(super) fn reusable(&self, i: usize, len: usize) -> bool {
        visit!(&self.width, b => b.rows.get_bucket(i).unwrap().body.reusable(len))
    }
    pub(super) fn resize_resident(&mut self, i: usize, old: usize, v: &[u8]) {
        visit!(&mut self.width, b => b.rows.get_bucket_mut(i).unwrap().resize_resident(old, v, &mut b.allocated));
    }
    pub(super) fn value_mut(&mut self, index: usize) -> &mut [u8] {''')
