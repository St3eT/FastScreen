//! Completes MP4 files. A video is recorded in fragments, each with its own
//! index, so a crash loses only the last one. Many programs do not like such
//! files, so in the end one common index is added and the fragments become
//! plain data. Nothing is copied or encoded again.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

/// An index larger than this is nonsense.
const MOST: u64 = 1 << 28;

#[derive(Clone, Copy)]
struct Sample {
    size: u32,
    duration: u32,
    /// Shown this much later than decoded.
    delay: i32,
    /// A picture that needs no other.
    key: bool,
}

#[derive(Default)]
struct Track {
    id: u32,
    /// Duration, size and flags of a sample that does not say its own.
    usual: [u32; 3],
    samples: Vec<Sample>,
    /// Where samples stand together and how many there are.
    chunks: Vec<(u64, u32)>,
}

impl Track {
    fn length(&self) -> u64 {
        self.samples.iter().map(|s| u64::from(s.duration)).sum()
    }
}

fn broken() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "not a complete video")
}

fn u32_at(b: &[u8], at: usize) -> io::Result<u32> {
    Ok(u32::from_be_bytes(b.get(at..at + 4).ok_or_else(broken)?.try_into().unwrap()))
}

fn u64_at(b: &[u8], at: usize) -> io::Result<u64> {
    Ok(u64::from(u32_at(b, at)?) << 32 | u64::from(u32_at(b, at + 4)?))
}

/// The name of a box, all of it and what is inside.
type Part<'a> = ([u8; 4], &'a [u8], &'a [u8]);

fn boxes(mut b: &[u8]) -> io::Result<Vec<Part<'_>>> {
    let mut all = Vec::new();
    while b.len() >= 8 {
        let size = u32_at(b, 0)? as usize;
        if size < 8 || size > b.len() {
            return Err(broken());
        }
        all.push((b[4..8].try_into().unwrap(), &b[..size], &b[8..size]));
        b = &b[size..];
    }
    Ok(all)
}

fn child<'a>(b: &'a [u8], name: &[u8; 4]) -> io::Result<&'a [u8]> {
    boxes(b)?.into_iter().find(|(n, ..)| n == name).map(|(_, _, inside)| inside).ok_or_else(broken)
}

fn make(name: &[u8; 4], inside: &[u8]) -> Vec<u8> {
    [&(inside.len() as u32 + 8).to_be_bytes(), &name[..], inside].concat()
}

/// A table: its name, the number of rows and the rows.
fn table(name: &[u8; 4], rows: usize, numbers: impl Iterator<Item = u32>) -> Vec<u8> {
    let mut b = vec![0; 4];
    b.extend((rows as u32).to_be_bytes());
    numbers.for_each(|n| b.extend(n.to_be_bytes()));
    make(name, &b)
}

/// Neighbours with the same value become one row.
fn runs(values: impl Iterator<Item = u32>) -> Vec<[u32; 2]> {
    let mut all: Vec<[u32; 2]> = Vec::new();
    for v in values {
        match all.last_mut() {
            Some(last) if last[1] == v => last[0] += 1,
            _ => all.push([1, v]),
        }
    }
    all
}

/// The header with another duration, which stands behind `between` bytes after
/// the two times. Written with long numbers, because short ones can overflow.
fn with_duration(name: &[u8; 4], b: &[u8], between: usize, duration: u64) -> io::Result<Vec<u8>> {
    let long = *b.first().ok_or_else(broken)? == 1;
    let times = if long { [u64_at(b, 4)?, u64_at(b, 12)?] } else { [u32_at(b, 4)?.into(), u32_at(b, 8)?.into()] };
    let middle = if long { 20 } else { 12 };
    let rest = middle + between + if long { 8 } else { 4 };
    let mut out = vec![1];
    out.extend(b.get(1..4).ok_or_else(broken)?);
    times.iter().for_each(|t| out.extend(t.to_be_bytes()));
    out.extend(b.get(middle..middle + between).ok_or_else(broken)?);
    out.extend(duration.to_be_bytes());
    out.extend(b.get(rest..).ok_or_else(broken)?);
    Ok(make(name, &out))
}

/// Units per second, in `mvhd` and `mdhd`.
fn timescale(b: &[u8]) -> io::Result<u64> {
    Ok(u32_at(b, if b.first() == Some(&1) { 20 } else { 12 })?.max(1).into())
}

/// Adds the samples of one fragment. `start` is where it begins in the file.
fn read_fragment(moof: &[u8], start: u64, tracks: &mut [Track]) -> io::Result<()> {
    let mut follows = start;
    for (_, _, traf) in boxes(moof)?.into_iter().filter(|(n, ..)| n == b"traf") {
        let head = child(traf, b"tfhd")?;
        let flags = u32_at(head, 0)?;
        let id = u32_at(head, 4)?;
        let track = tracks.iter_mut().find(|t| t.id == id).ok_or_else(broken)?;
        let mut at = 8;
        let mut base = if flags & 0x2_0000 != 0 { start } else { follows };
        if flags & 1 != 0 {
            base = u64_at(head, at)?;
            at += 8;
        }
        if flags & 2 != 0 {
            at += 4;
        }
        let mut usual = track.usual;
        for (value, bit) in usual.iter_mut().zip([8, 0x10, 0x20]) {
            if flags & bit != 0 {
                *value = u32_at(head, at)?;
                at += 4;
            }
        }
        // The time where the fragment begins, when it is written. The sample before lasts until then.
        if let Ok(time) = child(traf, b"tfdt") {
            let time = if time.first() == Some(&1) { u64_at(time, 4)? } else { u32_at(time, 4)?.into() };
            let gap = time.saturating_sub(track.length());
            if let Some(last) = track.samples.last_mut() {
                last.duration = last.duration.saturating_add(gap.min(u32::MAX.into()) as u32);
            }
        }
        for (_, _, run) in boxes(traf)?.into_iter().filter(|(n, ..)| n == b"trun") {
            let (flags, count) = (u32_at(run, 0)?, u32_at(run, 4)?);
            let mut at = 8;
            let mut next = |on: bool| -> io::Result<Option<u32>> {
                if !on {
                    return Ok(None);
                }
                at += 4;
                u32_at(run, at - 4).map(Some)
            };
            let mut place = match next(flags & 1 != 0)? {
                Some(offset) => base.checked_add_signed((offset as i32).into()).ok_or_else(broken)?,
                None => follows.max(base),
            };
            let mut first = next(flags & 4 != 0)?;
            if count > 0 {
                track.chunks.push((place, count));
            }
            for _ in 0..count {
                let duration = next(flags & 0x100 != 0)?.unwrap_or(usual[0]);
                let size = next(flags & 0x200 != 0)?.unwrap_or(usual[1]);
                let own = next(flags & 0x400 != 0)?;
                let key = first.take().or(own).unwrap_or(usual[2]) & 0x1_0000 == 0;
                let delay = next(flags & 0x800 != 0)?.unwrap_or(0) as i32;
                track.samples.push(Sample { size, duration, delay, key });
                place += u64::from(size);
            }
            follows = place;
        }
    }
    Ok(())
}

/// The index of samples.
fn sample_table(old: &[u8], t: &Track) -> io::Result<Vec<u8>> {
    let mut b = boxes(old)?.into_iter().find(|(n, ..)| n == b"stsd").ok_or_else(broken)?.1.to_vec();
    let lengths = runs(t.samples.iter().map(|s| s.duration));
    b.extend(table(b"stts", lengths.len(), lengths.into_iter().flatten()));
    if t.samples.iter().any(|s| s.delay != 0) {
        let delays = runs(t.samples.iter().map(|s| s.delay as u32));
        let mut delays = table(b"ctts", delays.len(), delays.into_iter().flatten());
        // Version 1 has signed numbers.
        delays[8] = u8::from(t.samples.iter().any(|s| s.delay < 0));
        b.extend(delays);
    }
    if t.samples.iter().any(|s| !s.key) {
        let keys: Vec<u32> = (1..).zip(&t.samples).filter(|(_, s)| s.key).map(|(i, _)| i).collect();
        b.extend(table(b"stss", keys.len(), keys.into_iter()));
    }
    let mut groups: Vec<[u32; 3]> = Vec::new();
    for (i, (_, count)) in (1..).zip(&t.chunks) {
        if groups.last().is_none_or(|g| g[1] != *count) {
            groups.push([i, *count, 1]);
        }
    }
    b.extend(table(b"stsc", groups.len(), groups.into_iter().flatten()));
    // One size for all samples, or 0, comes before their number.
    let mut sizes = vec![0; 8];
    sizes.extend((t.samples.len() as u32).to_be_bytes());
    t.samples.iter().for_each(|s| sizes.extend(s.size.to_be_bytes()));
    b.extend(make(b"stsz", &sizes));
    b.extend(table(b"co64", t.chunks.len(), t.chunks.iter().flat_map(|(at, _)| [(at >> 32) as u32, *at as u32])));
    Ok(make(b"stbl", &b))
}

/// The common index from the one at the beginning, which has no samples.
fn common_index(old: &[u8], tracks: &[Track]) -> io::Result<Vec<u8>> {
    let header = child(old, b"mvhd")?;
    let movie = timescale(header)?;
    let (mut inside, mut longest) = (Vec::new(), 0);
    for (name, whole, trak) in boxes(old)? {
        if name != *b"trak" {
            if name != *b"mvhd" && name != *b"mvex" {
                inside.extend(whole);
            }
            continue;
        }
        let head = child(trak, b"tkhd")?;
        let id = track_id(head)?;
        let track = tracks.iter().find(|t| t.id == id).ok_or_else(broken)?;
        // A track without samples confuses players.
        if track.samples.is_empty() {
            continue;
        }
        let media = child(trak, b"mdia")?;
        let media_header = child(media, b"mdhd")?;
        let length = (u128::from(track.length()) * u128::from(movie)).div_ceil(timescale(media_header)?.into()) as u64;
        longest = longest.max(length);
        let mut out = with_duration(b"tkhd", head, 8, length)?;
        for (name, whole, inside) in boxes(trak)? {
            match &name {
                b"tkhd" => {}
                b"edts" => out.extend(edit_list(inside, length)?),
                b"mdia" => {
                    let mut out_media = Vec::new();
                    for (name, whole, inside) in boxes(inside)? {
                        match &name {
                            b"mdhd" => out_media.extend(with_duration(b"mdhd", inside, 4, track.length())?),
                            b"minf" => {
                                let mut info = Vec::new();
                                for (name, whole, inside) in boxes(inside)? {
                                    if name == *b"stbl" { info.extend(sample_table(inside, track)?) } else { info.extend(whole) }
                                }
                                out_media.extend(make(b"minf", &info));
                            }
                            _ => out_media.extend(whole),
                        }
                    }
                    out.extend(make(b"mdia", &out_media));
                }
                _ => out.extend(whole),
            }
        }
        inside.extend(make(b"trak", &out));
    }
    if longest == 0 {
        return Err(broken());
    }
    let mut all = with_duration(b"mvhd", header, 4, longest)?;
    all.extend(inside);
    Ok(make(b"moov", &all))
}

/// In a file in fragments the last edit does not know its length yet.
fn edit_list(old: &[u8], length: u64) -> io::Result<Vec<u8>> {
    let mut list = child(old, b"elst")?.to_vec();
    let long = list.first() == Some(&1);
    let row = if long { 20 } else { 12 };
    if let Some(last) = (u32_at(&list, 4)? as usize).checked_sub(1) {
        let place = list.get_mut(8..).and_then(|b| b.chunks_exact_mut(row).nth(last)).ok_or_else(broken)?;
        if long {
            place[..8].copy_from_slice(&length.to_be_bytes());
        } else {
            place[..4].copy_from_slice(&u32::try_from(length).unwrap_or(u32::MAX).to_be_bytes());
        }
    }
    Ok(make(b"edts", &make(b"elst", &list)))
}

fn track_id(tkhd: &[u8]) -> io::Result<u32> {
    u32_at(tkhd, if tkhd.first() == Some(&1) { 20 } else { 12 })
}

fn read_at(f: &mut File, at: u64, size: u64) -> io::Result<Vec<u8>> {
    if size > MOST {
        return Err(broken());
    }
    let mut b = vec![0; size as usize];
    f.seek(SeekFrom::Start(at))?;
    f.read_exact(&mut b)?;
    Ok(b)
}

/// Makes an ordinary video from one in fragments, also when its end is
/// missing. Does nothing to a video that already is one. When it fails, the
/// file still plays as well as before.
pub fn finish(path: &Path) -> io::Result<()> {
    let mut f = OpenOptions::new().read(true).write(true).open(path)?;
    let all = f.metadata()?.len();
    let mut index: Option<(u64, Vec<u8>)> = None;
    let mut tracks: Vec<Track> = Vec::new();
    // A fragment counts once its data are complete.
    let mut waiting: Option<(u64, Vec<u8>)> = None;
    let (mut at, mut end) = (0, 0);
    while at + 8 <= all {
        let head = read_at(&mut f, at, 16.min(all - at))?;
        let (size, skip) = match u32_at(&head, 0)? {
            1 => (u64_at(&head, 8).unwrap_or(0), 16),
            n => (u64::from(n), 8),
        };
        if size < skip || size > all - at {
            break;
        }
        match &head[4..8] {
            b"moov" if index.is_none() => {
                let moov = read_at(&mut f, at + skip, size - skip)?;
                let Ok(more) = child(&moov, b"mvex") else { return Ok(()) };
                for (_, _, trak) in boxes(&moov)?.into_iter().filter(|(n, ..)| n == b"trak") {
                    tracks.push(Track { id: track_id(child(trak, b"tkhd")?)?, ..Default::default() });
                }
                for (_, _, b) in boxes(more)?.into_iter().filter(|(n, ..)| n == b"trex") {
                    let id = u32_at(b, 4)?;
                    if let Some(t) = tracks.iter_mut().find(|t| t.id == id) {
                        t.usual = [u32_at(b, 12)?, u32_at(b, 16)?, u32_at(b, 20)?];
                    }
                }
                index = Some((at, moov));
            }
            b"moof" => waiting = Some((at, read_at(&mut f, at + skip, size - skip)?)),
            b"mdat" => {
                if let Some((start, moof)) = waiting.take() {
                    // Zeros where a computer lost power are not a fragment.
                    if read_fragment(&moof, start, &mut tracks).is_err() {
                        break;
                    }
                    end = at + size;
                }
            }
            _ => {}
        }
        at += size;
    }
    let (start, moov) = index.ok_or_else(broken)?;
    let new = common_index(&moov, &tracks)?;
    f.set_len(end)?;
    f.seek(SeekFrom::Start(end))?;
    f.write_all(&new)?;
    f.sync_all()?;
    // Only now, in one step, the first index and all fragments become data.
    f.seek(SeekFrom::Start(start))?;
    f.write_all(&[&1u32.to_be_bytes(), &b"mdat"[..], &(end - start).to_be_bytes()].concat())?;
    f.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn numbers(n: &[u32]) -> Vec<u8> {
        n.iter().flat_map(|n| n.to_be_bytes()).collect()
    }

    /// Two pictures of 3 and 2 bytes in each fragment.
    fn fragment(start: usize, letter: u8) -> Vec<u8> {
        let build = |data: u32| {
            let run = make(b"trun", &numbers(&[0xF01, 2, data, 100, 3, 0, 0, 150, 2, 0x1_0000, 0]));
            let head = make(b"tfhd", &numbers(&[1, 7, 0, start as u32]));
            make(b"moof", &make(b"traf", &[head, run].concat()))
        };
        let size = build(0).len() as u32;
        [build(size + 8), make(b"mdat", &[letter; 5])].concat()
    }

    fn unfinished(fragments: u8) -> Vec<u8> {
        let table = make(b"stbl", &make(b"stsd", b"codec"));
        let media = make(b"mdia", &[make(b"mdhd", &numbers(&[0, 5, 6, 1000, 0, 0])), make(b"minf", &table)].concat());
        let track = make(b"trak", &[make(b"tkhd", &numbers(&[1, 5, 6, 7, 0, 0, 42])), media].concat());
        let more = make(b"mvex", &make(b"trex", &numbers(&[0, 7, 1, 0, 0, 0])));
        let moov = make(b"moov", &[make(b"mvhd", &numbers(&[0, 5, 6, 500, 0, 42])), track, more].concat());
        let mut b = [make(b"ftyp", b"mp42"), moov].concat();
        for i in 0..fragments {
            b.extend(fragment(b.len(), b'a' + i));
        }
        b
    }

    fn finished(name: &str, b: &[u8]) -> (io::Result<()>, Vec<u8>) {
        let path: PathBuf = std::env::temp_dir().join(format!("fastscreen-mp4-{name}-{}", std::process::id()));
        std::fs::write(&path, b).unwrap();
        let result = finish(&path);
        let after = std::fs::read(&path).unwrap();
        // Another time changes nothing.
        if result.is_ok() {
            finish(&path).unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), after);
        }
        std::fs::remove_file(&path).unwrap();
        (result, after)
    }

    #[test]
    fn fragments_get_one_index() {
        let (result, b) = finished("whole", &unfinished(2));
        result.unwrap();
        let data = 12;
        assert_eq!((&b[data + 4..data + 8], u32_at(&b, data).unwrap()), (&b"mdat"[..], 1));
        let end = data + u64_at(&b, data + 8).unwrap() as usize;
        let moov = child(&b[end..], b"moov").unwrap();
        assert!(child(moov, b"mvex").is_err());
        // 500 units of 1/1000 s, in a movie with 500 units per second.
        let header = child(moov, b"mvhd").unwrap();
        assert_eq!((timescale(header).unwrap(), u64_at(header, 24).unwrap(), u32_at(header, 32).unwrap()), (500, 250, 42));
        let track = child(moov, b"trak").unwrap();
        let head = child(track, b"tkhd").unwrap();
        assert_eq!((track_id(head).unwrap(), u64_at(head, 28).unwrap(), u32_at(head, 36).unwrap()), (7, 250, 42));
        let media = child(track, b"mdia").unwrap();
        assert_eq!(u64_at(child(media, b"mdhd").unwrap(), 24).unwrap(), 500);
        let index = child(child(media, b"minf").unwrap(), b"stbl").unwrap();
        assert_eq!(child(index, b"stsd").unwrap(), b"codec");
        assert_eq!(child(index, b"stts").unwrap(), numbers(&[0, 4, 1, 100, 1, 150, 1, 100, 1, 150]));
        assert_eq!(child(index, b"stss").unwrap(), numbers(&[0, 2, 1, 3]));
        assert_eq!(child(index, b"stsc").unwrap(), numbers(&[0, 1, 1, 2, 1]));
        assert_eq!(child(index, b"stsz").unwrap(), numbers(&[0, 0, 4, 3, 2, 3, 2]));
        let places = child(index, b"co64").unwrap();
        for (i, letter) in b"ab".iter().enumerate() {
            let at = u64_at(places, 8 + 8 * i).unwrap() as usize;
            assert_eq!(b[at..at + 5], [*letter; 5]);
        }
    }

    #[test]
    fn last_edit_gets_the_length() {
        let edits = |last: u32| make(b"elst", &numbers(&[0, 2, 30, u32::MAX, 0x1_0000, last, 200, 0x1_0000]));
        assert_eq!(edit_list(&edits(0), 250).unwrap(), make(b"edts", &edits(250)));
        assert!(edit_list(&make(b"elst", &numbers(&[0, 9])), 250).is_err());
    }

    #[test]
    fn unfinished_end_is_left_out() {
        let whole = unfinished(2);
        let (_, expected) = finished("two", &whole);
        let three = unfinished(3);
        for cut in whole.len()..three.len() {
            let (result, b) = finished("cut", &three[..cut]);
            assert!(result.is_ok() && b == expected, "cut at {cut}");
        }
        // Lost power leaves zeros.
        let (result, b) = finished("zeros", &[&whole[..], &[0; 50]].concat());
        assert!(result.is_ok() && b == expected);
    }

    #[test]
    fn nothing_recorded_is_an_error_and_other_files_stay() {
        for b in [unfinished(0), b"".to_vec(), b"something else, not a video".to_vec()] {
            let (result, after) = finished("nothing", &b);
            assert!(result.is_err() && after == b);
        }
        let ordinary = [make(b"ftyp", b"mp42"), make(b"moov", &make(b"mvhd", b"")), make(b"mdat", b"abc")].concat();
        let (result, after) = finished("ordinary", &ordinary);
        assert!(result.is_ok() && after == ordinary);
    }
}
