use super::{
    Bucket, ByteStore, ContainerDelta, Effect, Effects, NativeSet, Overlay, ScopeEntry, ScoreView,
    Table, io, member_effects,
};
impl ContainerDelta {
    #[cfg(feature = "persistence")]
    pub(crate) fn renewal(&self) -> Option<(usize, bool)> {
        (self.previous != self.deadline).then_some((self.len, self.protected))
    }
    pub(in crate::byte_memory::table::resident) fn members(&self) -> &[Effect] {
        let Effects::Members(ops) = &self.effects else {
            unreachable!()
        };
        ops
    }
    pub(in crate::byte_memory) fn needs_projection(&self) -> bool {
        matches!(
            self.effects,
            Effects::Fields {
                projected: false,
                ..
            }
        )
    }
    pub(in crate::byte_memory) fn validate(&self, entry: ScopeEntry<'_>) -> io::Result<()> {
        #[cfg(feature = "vector")]
        if let Effects::Vector { reset, ops, .. } = &self.effects {
            if let ScopeEntry::Vector {
                base: Some(base), ..
            } = entry
            {
                return if *reset {
                    Ok(())
                } else {
                    base.inner.validate_tx_ids(ops)
                };
            }
            if *reset && matches!(entry, ScopeEntry::Bytes(None)) {
                return Ok(());
            }
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "vector predecessor changed",
            ));
        }
        if let Effects::Sequence(p) = &self.effects {
            if let ScopeEntry::Sequences {
                base,
                expires_at,
                no_evict,
                ..
            } = entry
                && self.previous == expires_at
                && self.protected == no_evict
                && p.check(&base.pages)
            {
                return Ok(());
            }
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "sequence predecessor changed",
            ));
        }
        if let Effects::Scores {
            ops,
            after,
            previous,
        } = &self.effects
        {
            if let ScopeEntry::Scores {
                base,
                expires_at,
                no_evict,
                ..
            } = entry
                && base.canonical_len() == self.len
                && base.count() == self.count
                && self.previous == expires_at
                && self.protected == no_evict
                && ops.len() == previous.len()
                && ops
                    .iter()
                    .zip(previous)
                    .all(|((k, _), s)| base.score(k) == *s)
                && base.projected(ops)? == *after
            {
                return Ok(());
            }
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "sorted set predecessor changed",
            ));
        }
        if let Effects::Fields {
            ops,
            after,
            previous,
            ..
        } = &self.effects
        {
            if let ScopeEntry::Hash {
                base,
                expires_at,
                no_evict,
                ..
            } = entry
                && base.canonical_len() == self.len
                && base.count == self.count
                && self.previous == expires_at
                && self.protected == no_evict
                && ops.len() == previous.len()
                && ops
                    .iter()
                    .zip(previous)
                    .all(|((k, _), v)| base.field(k) == v.as_ref().map(|(v, t)| (v.as_slice(), *t)))
                && base.projected(ops)? == *after
            {
                return Ok(());
            }
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "hash predecessor changed",
            ));
        }
        if let ScopeEntry::Set {
            base,
            expires_at,
            no_evict,
            ..
        } = entry
            && base.canonical_len() == self.len
            && base.count() == self.count
            && base.terms.as_ref().map_or(0, |t| t.items.len()) == self.terms
            && self.protected == no_evict
            && self.previous == expires_at
            && self
                .members()
                .iter()
                .all(|op| base.state(&op.member) == op.prior)
        {
            return Ok(());
        }
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "container predecessor changed",
        ))
    }
}
impl ByteStore {
    // Keep the member delta through WAL acceptance. Only a compact predecessor
    // needs its small encoded replacement constructed for publication.
    pub(in crate::byte_memory) fn prepare_container_edit(
        &self,
        t: &Table,
        b: Option<Bucket>,
        key: &[u8],
        temp: Option<&mut NativeSet>,
        edit: &mut crate::TransactionEdit,
    ) -> bool {
        if let crate::TransactionEdit::Access(word) = *edit {
            if let Some(bucket) = b {
                t.set_access_word(bucket, word);
            }
            return false;
        }
        let crate::TransactionEdit::ContainerDelta(d) = &*edit else {
            return true;
        };
        if let Some(small) = temp {
            if d.timed {
                self.note_subexpiry(key);
            }
            for op in d.members() {
                small.apply_state(&op.member, op.state);
            }
            *edit = crate::TransactionEdit::Put {
                value: small.encode_members(),
                expires_at: d.deadline,
                no_evict: d.protected,
                access: d
                    .access
                    .map(crate::AccessMetadata::Word)
                    .unwrap_or_default(),
            };
        }
        true
    }
    pub(in crate::byte_memory) fn apply_container(
        &self,
        t: &mut Table,
        (hash, id): (u64, usize),
        key: &[u8],
        b: Option<Bucket>,
        d: &ContainerDelta,
    ) -> io::Result<Option<crate::byte_memory::table::RetiredPayload>> {
        #[cfg(not(feature = "vector"))]
        let _ = hash;
        #[cfg(feature = "vector")]
        if let Effects::Vector {
            reset,
            ops,
            dim,
            input_dim,
            m,
            ef,
            enc,
            start_vec,
            ..
        } = &d.effects
        {
            // Empty final rows use Change::Delete. A fresh generation has
            // no predecessor to mutate, even if an expired bucket remains.
            let (bucket, retired) = if *reset {
                let nv = crate::native::vector::diskann_store::NativeVector::from_seed(
                    *dim,
                    *input_dim,
                    *m,
                    *ef,
                    crate::native::Quantization::from_byte(*enc)?,
                    start_vec,
                    None,
                )?;
                nv.apply_tx_ops(ops)?;
                let old = self.install_vector_locked(t, hash, key, nv, d.deadline, d.protected);
                (t.find(hash, key).expect("installed vector"), old)
            } else {
                let bucket = b.expect("validated vector");
                let rv = t.resident_vector(bucket).expect("validated vector");
                rv.inner.apply_tx_ops(ops)?;
                if d.previous != d.deadline {
                    t.set_deadline(bucket, d.deadline);
                    self.note(&self.shards[id], key, d.deadline);
                }
                let old = if ops.is_empty() {
                    None
                } else {
                    t.invalidate_vector(bucket)
                };
                (bucket, old)
            };
            t.modified(bucket);
            t.touch(key);
            if let Some(word) = d.access {
                t.set_access_word(bucket, word);
            }
            return Ok(retired);
        }
        let b = b.expect("validated container");
        if d.previous != d.deadline {
            t.set_deadline(b, d.deadline);
            self.note(&self.shards[id], key, d.deadline);
        }
        let mut old = None;
        if let Effects::Sequence(p) = &d.effects {
            if !p.log().is_empty() {
                old = t.publish_sequence(b, p, || self.note_subexpiry(key));
            }
        } else if let Effects::Scores { ops, after, .. } = &d.effects {
            if !ops.is_empty() {
                old = t.publish_zset(b, ops, *after);
            }
        } else if let Effects::Fields { ops, after, .. } = &d.effects {
            if !ops.is_empty() {
                if d.timed {
                    self.note_subexpiry(key)
                }
                old = t.publish_hash(b, ops, *after);
            }
        } else if !d.members().is_empty() {
            if d.timed {
                self.note_subexpiry(key);
            }
            old = t.apply_members(b, d.members());
        }
        t.modified(b);
        t.touch(key);
        if let Some(word) = d.access {
            t.set_access_word(b, word);
        }
        Ok(old)
    }
}

impl Overlay<'_> {
    pub(super) fn effect(&self) -> io::Result<Option<crate::TransactionEdit>> {
        use crate::{Change, TransactionEdit};
        let v = self;
        if v.replaced.get() {
            return Ok(None);
        }
        if !v.changed.get() {
            return Ok(if v.count.get() == 0 {
                None
            } else {
                v.access
                    .as_ref()
                    .and_then(crate::AccessState::changed_word)
                    .map(TransactionEdit::Access)
            });
        }
        let access = v.access.as_ref().map(|a| a.word());
        let deadline = v.deadline.get();
        let edits = v.edits.borrow();
        if v.count.get() == 0 {
            Ok(Some(Change::Delete.into()))
        } else if v.reset.get().is_some() || v.base.count() == 0 {
            let names = edits
                .iter()
                .filter_map(|(m, s)| s.stamp().map(|at| (m.as_slice(), at)))
                .collect();
            let Change::Put { value, .. } = crate::native::encode_set_expirations(&names)? else {
                return Err(io::Error::other("empty rebuilt set"));
            };
            Ok(Some(TransactionEdit::Put {
                value,
                expires_at: deadline,
                no_evict: false,
                access: access.map(crate::AccessMetadata::Word).unwrap_or_default(),
            }))
        } else {
            let base = v.base;
            let (ops, timed) = member_effects(base, &edits);
            Ok(Some(TransactionEdit::ContainerDelta(Box::new(
                ContainerDelta {
                    effects: Effects::Members(
                        ops.into_iter()
                            .map(|op| Effect {
                                member: op.member.to_vec(),
                                prior: base.state(op.member),
                                state: op.state,
                                #[cfg(feature = "persistence")]
                                before: op.before,
                                #[cfg(feature = "persistence")]
                                after: op.after,
                            })
                            .collect(),
                    ),
                    previous: v.previous,
                    deadline,
                    protected: v.protected,
                    timed,
                    len: base.canonical_len(),
                    count: base.count(),
                    terms: base.terms.as_ref().map_or(0, |t| t.items.len()),
                    access,
                },
            ))))
        }
    }
}
