//! A code.ips made for the game's own code (v1.0.0) moved onto the update's (v1.2.0), which the port runs.
//!
//! The translation's patch writes its text over the English text the code holds (Shift-JIS, often in full-width
//! letters), in place, and points tables of pointers at the new strings. The update moved nearly everything:
//!
//! - each run of the patch is found again in the update's code by the bytes it overwrites in the game's own, with as
//!   much of what's around them as it takes to be found once;
//! - a pointer (an address in the code, which the game loads at 0x00100000) the game's own code holds or the patch
//!   writes is moved to where what it points at went in the update, so tables of them are found by their pointers
//!   moved, and the patch's pointers are written moved.

use std::collections::HashMap;

use crate::formats::ips_records;

/// where the game loads its code
const BASE: u32 = 0x0010_0000;

/// how the patch moved: the patch for the update's code, the runs it moved and the ones it couldn't place
pub struct Ported {
    pub patch: Vec<u8>,
    pub runs: usize,
    pub moved: usize,
    /// of those moved, the ones placed by how far the nearest one moved
    pub by_neighbour: usize,
    /// the pointers it wrote moved
    pub pointers: usize,
    /// where each pointer it wrote points, in the game's own code and in the update's, to check them by
    pub targets: Vec<(usize, usize)>,
    pub lost: Vec<(usize, usize)>,
}

/// a run of the patch: where, the bytes as it leaves them, and which of them it writes (the gaps between its
/// records stay as the code has them)
struct Run {
    offset: usize,
    bytes: Vec<u8>,
    written: Vec<bool>,
}

/// the records grouped in runs that touch or nearly touch
fn runs(records: &[(usize, Vec<u8>)], code: &[u8]) -> Vec<Run> {
    let mut sorted: Vec<&(usize, Vec<u8>)> = records.iter().collect();
    sorted.sort_by_key(|(offset, _)| *offset);
    let mut out: Vec<Run> = Vec::new();
    for (offset, data) in sorted {
        match out.last_mut() {
            Some(run) if *offset <= run.offset + run.bytes.len() + 8 => {
                while run.offset + run.bytes.len() < *offset {
                    let at = run.offset + run.bytes.len();
                    run.bytes.push(code.get(at).copied().unwrap_or(0));
                    run.written.push(false);
                }
                for (i, byte) in data.iter().enumerate() {
                    let at = offset - run.offset + i;
                    if at < run.bytes.len() {
                        run.bytes[at] = *byte;
                        run.written[at] = true;
                    } else {
                        run.bytes.push(*byte);
                        run.written.push(true);
                    }
                }
            }
            _ => out.push(Run { offset: *offset, bytes: data.clone(), written: vec![true; data.len()] }),
        }
    }
    out
}

/// where needle is in haystack, up to two places
fn find(haystack: &[u8], needle: &[u8]) -> Vec<usize> {
    let mut found = Vec::new();
    if needle.is_empty() || needle.len() > haystack.len() {
        return found;
    }
    let first = needle[0];
    let mut at = 0;
    while at + needle.len() <= haystack.len() {
        match haystack[at..=haystack.len() - needle.len()].iter().position(|&b| b == first) {
            Some(i) => {
                let start = at + i;
                if &haystack[start..start + needle.len()] == needle {
                    found.push(start);
                    if found.len() == 2 {
                        break;
                    }
                }
                at = start + 1;
            }
            None => break,
        }
    }
    found
}

fn word(code: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(code.get(at..at + 4)?.try_into().ok()?))
}

/// the moving of offsets in the game's own code to the update's
struct Mover<'a> {
    own: &'a [u8],
    update: &'a [u8],
    /// the runs placed so far: (offset, length, where in the update)
    placed: Vec<(usize, usize, usize)>,
    cache: HashMap<usize, Option<usize>>,
}

impl Mover<'_> {
    fn is_pointer(&self, value: u32) -> bool {
        value >= BASE && ((value - BASE) as usize) < self.own.len()
    }

    /// where the len bytes at offset are in the update's code: found once with as much around them, before, after
    /// or both, as it takes
    fn locate(&self, offset: usize, len: usize) -> Option<usize> {
        if offset + len > self.own.len() {
            return None;
        }
        for (before, after) in [(true, true), (true, false), (false, true)] {
            for extra in [0usize, 4, 8, 16, 32, 64, 128] {
                let from = if before { offset.saturating_sub(extra) } else { offset };
                let to = if after { (offset + len + extra).min(self.own.len()) } else { offset + len };
                match find(self.update, &self.own[from..to]).as_slice() {
                    [one] => return Some(one + (offset - from)),
                    [] => break,
                    _ => {}
                }
            }
        }
        None
    }

    /// as far as the nearest run placed moved, when the bytes around are mostly as they were
    fn by_neighbour(&self, offset: usize, len: usize) -> Option<usize> {
        let &(near, _, at) = self.placed.iter().min_by_key(|(o, _, _)| o.abs_diff(offset))?;
        let shift = at as isize - near as isize;
        let (from, to) = (offset.saturating_sub(32), (offset + len + 32).min(self.own.len()));
        let same = (from..to).filter(|&i| self.update.get((i as isize + shift) as usize) == self.own.get(i)).count();
        (same * 10 >= (to - from) * 7).then_some((offset as isize + shift) as usize)
    }

    /// where an offset of the game's own code went in the update's
    fn offset(&mut self, offset: usize) -> Option<usize> {
        if let Some(&(run, _, at)) = self.placed.iter().find(|(o, len, _)| offset >= *o && offset < o + len) {
            return Some(at + offset - run);
        }
        if let Some(cached) = self.cache.get(&offset) {
            return *cached;
        }
        let moved = self.locate(offset, 4).or_else(|| self.by_neighbour(offset, 4));
        self.cache.insert(offset, moved);
        moved
    }

    /// a pointer of the game's own code moved to the update's
    fn pointer(&mut self, value: u32) -> Option<u32> {
        let moved = self.offset((value - BASE) as usize)?;
        Some(BASE + moved as u32)
    }

    /// the bytes from..to of the game's own code with its pointers moved, or none when one can't be
    fn with_pointers_moved(&mut self, from: usize, to: usize) -> Option<Vec<u8>> {
        let mut bytes = self.own.get(from..to)?.to_vec();
        let mut at = from.next_multiple_of(4);
        while at + 4 <= to {
            let value = word(self.own, at)?;
            if self.is_pointer(value) {
                let moved = self.pointer(value)?;
                bytes[at - from..at - from + 4].copy_from_slice(&moved.to_le_bytes());
            }
            at += 4;
        }
        Some(bytes)
    }

    /// where a run that holds pointers is in the update's code, found by its pointers moved
    fn locate_table(&mut self, offset: usize, len: usize) -> Option<usize> {
        for extra in [0usize, 8, 16, 32, 64] {
            let from = offset.saturating_sub(extra) / 4 * 4;
            let to = ((offset + len + extra).min(self.own.len()) / 4 * 4).max(from + 4);
            let needle = self.with_pointers_moved(from, to)?;
            match find(self.update, &needle).as_slice() {
                [one] => return Some(one + (offset - from)),
                [] => return None,
                _ => {}
            }
        }
        None
    }
}

/// the patch moved from the game's own code onto the update's
pub fn port(patch: &[u8], own: &[u8], update: &[u8]) -> Ported {
    let records = ips_records(patch);
    let runs = runs(&records, own);
    let mut mover = Mover { own, update, placed: Vec::new(), cache: HashMap::new() };
    // the runs found by their bytes
    let mut places: Vec<Option<usize>> = runs.iter().map(|run| mover.locate(run.offset, run.bytes.len())).collect();
    mover.placed = runs.iter().zip(&places).filter_map(|(run, at)| at.map(|at| (run.offset, run.bytes.len(), at))).collect();
    let found = mover.placed.len();
    // tables of pointers, found by their pointers moved; then the rest by their neighbours
    let mut by_neighbour = 0;
    for (run, place) in runs.iter().zip(places.iter_mut()) {
        if place.is_some() {
            continue;
        }
        *place = mover.locate_table(run.offset, run.bytes.len());
        if place.is_none() {
            *place = mover.by_neighbour(run.offset, run.bytes.len());
            by_neighbour += place.is_some() as usize;
        }
        if let Some(at) = *place {
            mover.placed.push((run.offset, run.bytes.len(), at));
        }
    }
    // what it writes, its pointers moved
    let mut out: Vec<(usize, Vec<u8>)> = Vec::new();
    let mut lost = Vec::new();
    let mut pointers = 0;
    let mut targets = Vec::new();
    for (run, place) in runs.iter().zip(&places) {
        let Some(at) = *place else {
            lost.push((run.offset, run.bytes.len()));
            continue;
        };
        let mut bytes = run.bytes.clone();
        let mut written = run.written.clone();
        // each whole word it writes into that held a pointer and still does: the pointer moved
        let first = run.offset / 4 * 4;
        let mut word_at = first;
        while word_at < run.offset + bytes.len() {
            let inside = |i: usize| i >= run.offset && i < run.offset + run.written.len() && run.written[i - run.offset];
            if (word_at..word_at + 4).any(inside) {
                let old = word(own, word_at).unwrap_or(0);
                let new: [u8; 4] = std::array::from_fn(|k| {
                    let i = word_at + k;
                    if inside(i) { run.bytes[i - run.offset] } else { own.get(i).copied().unwrap_or(0) }
                });
                let new = u32::from_le_bytes(new);
                if mover.is_pointer(old) && mover.is_pointer(new) {
                    if let Some(moved) = mover.pointer(new) {
                        pointers += 1;
                        targets.push(((new - BASE) as usize, (moved - BASE) as usize));
                        // the whole word, which may start before the run
                        out.push((at + word_at - run.offset, moved.to_le_bytes().to_vec()));
                        for k in 0..4 {
                            let i = word_at + k;
                            if i >= run.offset && i < run.offset + bytes.len() {
                                written[i - run.offset] = false;
                            }
                        }
                    }
                }
            }
            word_at += 4;
        }
        // the rest as it writes it
        let mut i = 0;
        while i < bytes.len() {
            if !written[i] {
                i += 1;
                continue;
            }
            let start = i;
            while i < bytes.len() && written[i] {
                i += 1;
            }
            out.push((at + start, bytes[start..i].to_vec()));
        }
        bytes.clear();
    }
    out.sort_by_key(|(offset, _)| *offset);
    let moved = places.iter().filter(|p| p.is_some()).count();
    let _ = found;
    Ported { patch: write_ips(&out), runs: runs.len(), moved, by_neighbour, pointers, targets, lost }
}

/// an IPS patch of records, with 32-bit offsets when one needs them
fn write_ips(records: &[(usize, Vec<u8>)]) -> Vec<u8> {
    let wide = records.iter().any(|(offset, data)| offset + data.len() > 0xFF_FFFF);
    let mut out = if wide { b"IPS32".to_vec() } else { b"PATCH".to_vec() };
    for (offset, data) in records {
        for chunk_start in (0..data.len()).step_by(0xFFFF) {
            let chunk = &data[chunk_start..(chunk_start + 0xFFFF).min(data.len())];
            let at = offset + chunk_start;
            if wide {
                out.extend_from_slice(&(at as u32).to_be_bytes());
            } else {
                // (the code is far shorter than 0x454F46, the offset that would read as "EOF")
                out.extend_from_slice(&(at as u32).to_be_bytes()[1..]);
            }
            out.extend_from_slice(&(chunk.len() as u16).to_be_bytes());
            out.extend_from_slice(chunk);
        }
    }
    out.extend_from_slice(if wide { b"EEOF" } else { b"EOF" });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// code of n pseudo-random bytes that never look like pointers
    fn noise(n: usize, seed: u32) -> Vec<u8> {
        (0..n as u32).map(|i| ((i.wrapping_mul(2654435761).wrapping_add(seed) >> 13) as u8) | 0x80).collect()
    }

    #[test]
    fn a_run_moves_where_its_bytes_went() {
        let own = noise(200, 1);
        // the update: 13 bytes in front, the rest as it was
        let mut update = vec![0xEE; 13];
        update.extend_from_slice(&own);
        let patch = write_ips(&[(50, b"Ola".to_vec()), (55, b"!".to_vec())]);
        let ported = port(&patch, &own, &update);
        assert_eq!(ported.lost, vec![]);
        let patched = zakuro_fs::patch::ips(&ported.patch, &update).unwrap();
        assert_eq!(&patched[63..66], b"Ola");
        assert_eq!(patched[68], b'!');
        // the gap between the two stays as it was
        assert_eq!(patched[66..68], update[66..68]);
    }

    #[test]
    fn a_table_of_pointers_moves_with_what_they_point_at() {
        // strings at 0..96, a table of two pointers to them at 96
        let mut own = noise(96, 2);
        own.extend_from_slice(&(BASE + 10).to_le_bytes());
        own.extend_from_slice(&(BASE + 40).to_le_bytes());
        own.extend_from_slice(&noise(40, 3));
        // the update: 16 bytes in front of everything, the table's pointers moved with it
        let mut update = vec![0xEE; 16];
        update.extend_from_slice(&own[..96]);
        update.extend_from_slice(&(BASE + 26).to_le_bytes());
        update.extend_from_slice(&(BASE + 56).to_le_bytes());
        update.extend_from_slice(&own[104..]);
        // the patch points the second pointer 2 bytes earlier, by its low byte
        let patch = write_ips(&[(100, vec![38])]);
        let ported = port(&patch, &own, &update);
        assert_eq!(ported.lost, vec![]);
        let patched = zakuro_fs::patch::ips(&ported.patch, &update).unwrap();
        assert_eq!(word(&patched, 116), Some(BASE + 54));
        assert_eq!(word(&patched, 112), Some(BASE + 26));
    }
}
