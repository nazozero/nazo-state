use super::{Cow, Reader, append, corrupt, invalid, io};

/// A bounded t-digest. Unmerged centroids retain input order until compression.
pub struct Digest<'a> {
    pub compression: u64,
    compression_value: f64,
    pub merged: u32,
    pub merged_weight: u64,
    pub unmerged_weight: u64,
    pub compressions: u64,
    pub min: f64,
    pub max: f64,
    data: Cow<'a, [u8]>,
}
fn weighted(a: f64, aw: f64, b: f64, bw: f64) -> f64 {
    ((a * aw + b * bw) / (aw + bw)).max(a.min(b)).min(a.max(b))
}
impl<'a> Digest<'a> {
    pub fn new(compression: u64) -> io::Result<Self> {
        if compression == 0 {
            return Err(invalid(
                "ERR T-Digest: compression parameter needs to be a positive integer",
            ));
        }
        if compression
            .checked_mul(6)
            .and_then(|n| n.checked_add(10))
            .is_none_or(|n| n > i32::MAX as u64)
        {
            return Err(invalid("ERR T-Digest: allocation failed"));
        }
        Ok(Self {
            compression,
            compression_value: compression as f64,
            merged: 0,
            merged_weight: 0,
            unmerged_weight: 0,
            compressions: 0,
            min: f64::MAX,
            max: -f64::MAX,
            data: Cow::Owned(Vec::new()),
        })
    }
    /// Restore the merged centroid image without re-sampling or recompressing it.
    /// Redis snapshots can carry a fractional compression setting even though
    /// the command that creates a digest accepts only an integer setting.
    pub fn from_parts(
        compression: f64,
        min: f64,
        max: f64,
        compressions: u64,
        data: Cow<'a, [u8]>,
    ) -> io::Result<Self> {
        let integral = compression as u64;
        if !compression.is_finite()
            || compression <= 0.
            || integral > (i32::MAX as u64 - 10) / 6
            || !min.is_finite()
            || !max.is_finite()
            || compressions >= i64::MAX as u64
            || !data.len().is_multiple_of(16)
            || data.len() / 16 > (6 * integral + 10) as usize
        {
            return Err(corrupt());
        }
        let mut weight = 0u64;
        for centroid in data.as_chunks::<16>().0 {
            let mean = f64::from_le_bytes(centroid[..8].try_into().expect("mean"));
            let count = u64::from_le_bytes(centroid[8..].try_into().expect("weight"));
            weight = weight.checked_add(count).ok_or_else(corrupt)?;
            if !mean.is_finite() || count == 0 || weight > i64::MAX as u64 {
                return Err(corrupt());
            }
        }
        Ok(Self {
            compression: integral,
            compression_value: compression,
            merged: (data.len() / 16) as u32,
            merged_weight: weight,
            unmerged_weight: 0,
            compressions,
            min,
            max,
            data,
        })
    }
    pub fn compression_value(&self) -> f64 {
        self.compression_value
    }
    pub fn centroids(&self) -> &[u8] {
        &self.data
    }
    pub fn capacity(&self) -> u64 {
        6 * self.compression + 10
    }
    pub fn nodes(&self) -> usize {
        self.data.len() / 16
    }
    pub fn size(&self) -> u64 {
        self.merged_weight + self.unmerged_weight
    }
    fn centroid(&self, at: usize) -> (f64, u64) {
        let bytes = &self.data[at * 16..at * 16 + 16];
        (
            f64::from_le_bytes(bytes[..8].try_into().expect("mean")),
            u64::from_le_bytes(bytes[8..].try_into().expect("weight")),
        )
    }
    pub fn reset(&mut self) {
        self.merged = 0;
        self.merged_weight = 0;
        self.unmerged_weight = 0;
        self.compressions = 0;
        self.min = f64::MAX;
        self.max = -f64::MAX;
        self.data = Cow::Owned(Vec::new());
    }
    fn compression_work(&self) -> usize {
        if self.unmerged_weight == 0 {
            0
        } else {
            self.nodes().saturating_mul(
                (self.nodes().checked_ilog2().unwrap_or(0) as usize)
                    .saturating_mul(4)
                    .saturating_add(8),
            )
        }
    }
    pub fn query_work(&self, queries: usize) -> usize {
        self.compression_work()
            .saturating_add(self.nodes().saturating_mul(queries).saturating_mul(3))
    }
    pub fn compress_bounded(&mut self, work: &mut usize, byte_limit: usize) -> io::Result<()> {
        *work = work
            .checked_sub(self.compression_work())
            .ok_or_else(|| crate::resource_limit("digest exceeds work budget"))?;
        if self.data.len().saturating_add(62) > byte_limit {
            return Err(crate::resource_limit("sketch exceeds value budget"));
        }
        self.compress();
        Ok(())
    }
    pub fn add_bounded(
        &mut self,
        mean: f64,
        weight: u64,
        work: &mut usize,
        byte_limit: usize,
    ) -> io::Result<()> {
        *work = work
            .checked_sub(1)
            .ok_or_else(|| crate::resource_limit("digest exceeds work budget"))?;
        if self.nodes() as u64 >= self.capacity() - 1 {
            self.compress_bounded(work, byte_limit)?;
        }
        if self.data.len().saturating_add(78) > byte_limit {
            return Err(crate::resource_limit("sketch exceeds value budget"));
        }
        self.add(mean, weight)
    }
    pub fn append_digest_bounded(
        &mut self,
        other: &Digest<'_>,
        work: &mut usize,
        byte_limit: usize,
    ) -> io::Result<()> {
        self.compress_bounded(work, byte_limit)?;
        for i in 0..other.nodes() {
            let (mean, weight) = other.centroid(i);
            self.add_bounded(mean, weight, work, byte_limit)?;
        }
        Ok(())
    }
    pub fn add(&mut self, mean: f64, weight: u64) -> io::Result<()> {
        if !mean.is_finite() {
            return Err(invalid("ERR T-Digest: overflow detected"));
        }
        if self.nodes() as u64 >= self.capacity() - 1 {
            self.compress();
        }
        if self.nodes() as u64 >= self.capacity()
            || self
                .size()
                .checked_add(weight)
                .is_none_or(|n| n > i64::MAX as u64)
        {
            return Err(invalid("ERR T-Digest: overflow detected"));
        }
        if mean < self.min {
            self.min = mean;
        }
        if mean > self.max {
            self.max = mean;
        }
        self.unmerged_weight += weight;
        let data = self.data.to_mut();
        data.extend(mean.to_le_bytes());
        data.extend(weight.to_le_bytes());
        Ok(())
    }
    pub fn compress(&mut self) {
        if self.unmerged_weight == 0 {
            return;
        }
        let mut points: Vec<_> = (0..self.nodes()).map(|i| self.centroid(i)).collect();
        let depth = points.len().ilog2() as usize * 2;
        sort_centroids(&mut points, depth);
        let total = self.size();
        let scale = self.compression_value
            / (2. * std::f64::consts::PI * total as f64 * (total as f64).ln());
        let mut done = 0.;
        let mut at = 0;
        for i in 1..points.len() {
            let weight = points[at].1 + points[i].1;
            let q0 = done / total as f64;
            let q1 = (done + weight as f64) / total as f64;
            let z = weight as f64 * scale;
            if z <= q0 * (1. - q0) && z <= q1 * (1. - q1) {
                points[at].1 = weight;
                points[at].0 += (points[i].0 - points[at].0) * points[i].1 as f64 / weight as f64;
            } else {
                done += points[at].1 as f64;
                at += 1;
                points[at] = points[i];
            }
        }
        points.truncate(at + 1);
        let mut data = Vec::with_capacity(points.len() * 16);
        for (mean, weight) in &points {
            data.extend(mean.to_le_bytes());
            data.extend(weight.to_le_bytes());
        }
        self.data = Cow::Owned(data);
        self.merged = points.len() as u32;
        self.merged_weight = total;
        self.unmerged_weight = 0;
        self.compressions += 1;
    }
    pub fn append_digest(&mut self, other: &Digest<'_>) -> io::Result<()> {
        self.compress();
        for i in 0..other.nodes() {
            let (mean, weight) = other.centroid(i);
            self.add(mean, weight)?;
        }
        Ok(())
    }
    pub fn cdf(&self, value: f64) -> f64 {
        if self.merged == 0 {
            return f64::NAN;
        }
        if value < self.min {
            return 0.;
        }
        if value > self.max {
            return 1.;
        }
        if self.merged == 1 {
            return 0.5;
        }
        let total = self.merged_weight as f64;
        let (first, first_weight) = self.centroid(0);
        let (last, last_weight) = self.centroid(self.merged as usize - 1);
        if value < first {
            return if value == self.min {
                0.5 / total
            } else {
                (1. + (value - self.min) / (first - self.min) * (first_weight as f64 / 2. - 1.))
                    / total
            };
        }
        if value > last {
            return if value == self.max {
                1. - 0.5 / total
            } else {
                1. - (1. + (self.max - value) / (self.max - last) * (last_weight as f64 / 2. - 1.))
                    / total
            };
        }
        let mut before = 0.;
        let mut i = 0;
        while i + 1 < self.merged as usize {
            let (mean, weight) = self.centroid(i);
            if mean == value {
                let mut same = 0u64;
                while i < self.merged as usize && self.centroid(i).0 == value {
                    same += self.centroid(i).1;
                    i += 1;
                }
                return (before + same as f64 / 2.) / total;
            }
            let (next, next_weight) = self.centroid(i + 1);
            if mean <= value && value < next {
                if weight == 1 && next_weight == 1 {
                    return (before + 1.) / total;
                }
                let left = if weight == 1 { 0.5 } else { 0. };
                let right = if weight != 1 && next_weight == 1 {
                    0.5
                } else {
                    0.
                };
                let between = (weight as f64 + next_weight as f64) / 2.;
                let base = before + weight as f64 / 2. + left;
                return (base + (between - left - right) * (value - mean) / (next - mean)) / total;
            }
            before += weight as f64;
            i += 1;
        }
        1. - 0.5 / total
    }
    pub fn quantile(&self, q: f64) -> f64 {
        if self.merged == 0 {
            return f64::NAN;
        }
        if self.merged == 1 {
            return self.centroid(0).0;
        }
        let index = q * self.merged_weight as f64;
        if index < 1. {
            return self.min;
        }
        let (first, fw) = self.centroid(0);
        let (last, lw) = self.centroid(self.merged as usize - 1);
        let (fw, lw, total) = (fw as f64, lw as f64, self.merged_weight as f64);
        if fw > 1. && index < fw / 2. {
            return self.min + (index - 1.) / (fw / 2. - 1.) * (first - self.min);
        }
        if index > total - 1. {
            return self.max;
        }
        if lw > 1. && total - index <= lw / 2. {
            return self.max - (total - index - 1.) / (lw / 2. - 1.) * (self.max - last);
        }
        let mut position = fw / 2.;
        for i in 0..self.merged as usize - 1 {
            let (left, left_count) = self.centroid(i);
            let (right, right_count) = self.centroid(i + 1);
            let step = (left_count as f64 + right_count as f64) / 2.;
            if position + step > index {
                if left_count == 1 && index - position < 0.5 {
                    return left;
                }
                if right_count == 1 && position + step - index <= 0.5 {
                    return right;
                }
                let x = index - position - if left_count == 1 { 0.5 } else { 0. };
                let y = position + step - index - if right_count == 1 { 0.5 } else { 0. };
                return weighted(left, y, right, x);
            }
            position += step;
        }
        let x = index - total - lw / 2.;
        weighted(last, x, self.max, lw / 2. - x)
    }
    pub fn trimmed_mean(&self, low: f64, high: f64) -> f64 {
        if self.merged == 0 {
            return f64::NAN;
        }
        if self.merged == 1 {
            return self.centroid(0).0;
        }
        let lo = (self.merged_weight as f64 * low).floor();
        let hi = (self.merged_weight as f64 * high).ceil();
        let (mut done, mut sum, mut count) = (0., 0., 0.);
        for i in 0..self.merged as usize {
            let (mean, weight) = self.centroid(i);
            let add =
                (weight as f64 - (lo - done).max(0.).min(weight as f64)).min((hi - done).max(0.));
            done += weight as f64;
            sum += mean * add;
            count += add;
            if done >= hi {
                break;
            }
        }
        sum / count
    }
    pub(super) fn encode(&self, out: &mut Vec<u8>) -> io::Result<()> {
        let extended = self.compression_value != self.compression as f64;
        out.extend((self.compression | (u64::from(extended) << 63)).to_le_bytes());
        if extended {
            out.extend(self.compression_value.to_le_bytes());
        }
        out.extend(self.merged.to_le_bytes());
        for n in [self.merged_weight, self.unmerged_weight, self.compressions] {
            out.extend(n.to_le_bytes());
        }
        for n in [self.min, self.max] {
            out.extend(n.to_le_bytes());
        }
        append(out, &self.data)
    }
    pub(super) fn decode(rd: &mut Reader<'a>) -> io::Result<Self> {
        let encoded = rd.u64()?;
        let compression = encoded & !(1 << 63);
        let compression_value = if encoded >> 63 != 0 {
            rd.float()?
        } else {
            compression as f64
        };
        let merged = rd.u32()?;
        let merged_weight = rd.u64()?;
        let unmerged_weight = rd.u64()?;
        let compressions = rd.u64()?;
        let min = rd.float()?;
        let max = rd.float()?;
        let data = Cow::Borrowed(rd.bytes()?);
        if !compression_value.is_finite()
            || compression_value <= 0.
            || compression_value as u64 != compression
            || compression > (i32::MAX as u64 - 10) / 6
            || !data.len().is_multiple_of(16)
            || merged as usize > data.len() / 16
            || data.len() / 16 > (6 * compression + 10) as usize
        {
            return Err(corrupt());
        }
        Ok(Self {
            compression,
            compression_value,
            merged,
            merged_weight,
            unmerged_weight,
            compressions,
            min,
            max,
            data,
        })
    }
}

// Equal-mean centroids can carry different weights. Keep the release module's
// deterministic partition order so subsequent compression has the same boundaries.
fn sort_centroids(points: &mut [(f64, u64)], depth: usize) {
    if points.len() <= 17 {
        // The reference compares floating values, so signed zeros are equal.
        // Keeping their insertion order also keeps equal-mean weighted nodes
        // on the same compression boundaries.
        points.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        return;
    }
    if depth == 0 {
        fn down(points: &mut [(f64, u64)], mut root: usize) {
            while root < points.len() / 2 {
                let mut next = root * 2 + 1;
                if next + 1 < points.len() && points[next].0 < points[next + 1].0 {
                    next += 1;
                }
                if points[root].0 >= points[next].0 {
                    break;
                }
                points.swap(root, next);
                root = next;
            }
        }
        for i in (0..points.len() / 2).rev() {
            down(points, i);
        }
        for end in (1..points.len()).rev() {
            points.swap(0, end);
            down(&mut points[..end], 0);
        }
        return;
    }
    let last = points.len() - 1;
    let mid = last / 2;
    if points[mid].0 < points[0].0 {
        points.swap(0, mid);
    }
    if points[last].0 < points[0].0 {
        points.swap(0, last);
    }
    if points[last].0 < points[mid].0 {
        points.swap(mid, last);
    }
    let pivot = points[mid].0;
    let (mut low, mut scan, mut high) = (0, 0, points.len());
    while scan < high {
        if points[scan].0 < pivot {
            points.swap(scan, low);
            low += 1;
            scan += 1;
        } else if points[scan].0 > pivot {
            high -= 1;
            points.swap(scan, high);
        } else {
            scan += 1;
        }
    }
    sort_centroids(&mut points[..low], depth - 1);
    sort_centroids(&mut points[high..], depth - 1);
}
