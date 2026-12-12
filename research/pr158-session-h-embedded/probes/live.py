from pathlib import Path
def sub(fn,old,new):
    p=Path('src/byte_memory/'+fn+'.rs')
    s=p.read_text()
    assert s.count(old)==1, fn
    p.write_text(s.replace(old,new))
sub('mod','''                    && prev.is_some_and(|row| {
                        row.expires_at == expires_at && row.value.len() == value.as_ref().len()
                    })
                    && !guard.needs_write_observation()
                    && !Self::search_metadata_key(key)
                {
                    guard.replace_compact(i, value.as_ref());''','''                    && let Some(row) = prev
                    && row.expires_at == expires_at
                    && row.value.len() == value.as_ref().len()
                    && (expires_at.is_none() || row.access.is_none())
                    && !Self::search_metadata_key(key)
                {
                    // Observe the word after the callback. A tracked finite
                    // predecessor can expire during it and needs recapture.
                    let word = row.access.map(|access| access.word());
                    guard.replace_compact(i, key, value.as_ref(), word);''')
sub('usage','''    pub(super) fn replace_compact(mut self, i: usize, value: &[u8]) {
        self.guard
            .value_mut(super::table::Bucket::Short(i))
            .copy_from_slice(value);
    }''','''    pub(super) fn replace_compact(mut self, i: usize, key: &[u8], value: &[u8], word: Option<u32>) {
        // A stable owner can't move. Keep the same pre-write notification
        // and post-write access semantics without rediscovering the bucket.
        let bucket = super::table::Bucket::Short(i);
        self.guard.touch(key);
        self.guard.value_mut(bucket).copy_from_slice(value);
        if let Some(word) = word {
            self.guard.finish_access_at(bucket, word, true);
        }
    }''')
sub('table','''            self.set_access_word(
                bucket,
                if word == 0 {
                    crate::AccessConfig::modified_word(0)
                } else {
                    word
                },
            );
            if logical {
                self.modified(bucket);
            }
        }
    }''','''            self.finish_access_at(bucket, word, logical);
        }
    }
    pub(super) fn finish_access_at(&self, bucket: Bucket, word: u32, logical: bool) {
        self.set_access_word(
            bucket,
            if word == 0 {
                crate::AccessConfig::modified_word(0)
            } else {
                word
            },
        );
        if logical {
            self.modified(bucket);
        }
    }''')
