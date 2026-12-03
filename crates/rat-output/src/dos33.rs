//! Apple II DOS 3.3 disk images (DSK, DOS order): a 140 KB image with the
//! program as one binary (`B`) file.
//!
//! Layout (*Beneath Apple DOS*, chapter 4): 35 tracks of 16 sectors of
//! 256 bytes. The VTOC sits at track 17 sector 0 (catalog pointer, DOS
//! release 3, volume number, 122 track/sector pairs per list, 35 tracks,
//! 16 sectors, 256 bytes, the free-sector bitmap: four bytes a track, bit
//! 7 of the first byte = sector 15 … bit 0 of the second = sector 0). The
//! catalog runs from sector 15 of track 17 down to sector 1, each sector
//! linked to the next and holding seven 35-byte entries (track/sector
//! list, file type, 30-character name in high-bit ASCII padded with
//! `$A0`, sector count). A track/sector list names the data sectors in
//! order from offset `$0C`. A binary file begins with its load address
//! and length (little endian). Tracks 0–2 are reserved for DOS (the image
//! holds none: boot a DOS and `BRUN` the file); mimic reads the image in
//! DOS 3.3 order (`media::a2disk`).
//!
//! With `boot` the disk also starts by itself, without DOS: track 0
//! sector 0 holds a loader (`dos33_boot.rat`) that the Disk II boot ROM
//! runs. It reads a second copy of the program, stored page by page in
//! physical sector order from track 0 sector 1 on, through the ROM's own
//! read loop, steps the head between the tracks and jumps to `exec`.
//! Those tracks are marked used, so the catalogued copy stays loadable
//! with `BRUN` from a DOS disk.

use crate::{extent, flatten, Chunk};

pub const TRACKS: usize = 35;
pub const SECTORS: usize = 16;
pub const SECTOR: usize = 256;
pub const VTOC_TRACK: usize = 17;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DskOptions {
    /// Catalog name (up to 30 characters).
    pub name: String,
    pub volume: u8,
    /// File type byte (`$04` binary).
    pub file_type: u8,
    pub locked: bool,
    /// Make the disk boot the program without DOS.
    pub boot: bool,
    /// Start address for `boot` (default: the load address).
    pub exec: Option<u16>,
}

impl Default for DskOptions {
    fn default() -> Self {
        DskOptions { name: "PROGRAM".into(), volume: 254, file_type: 0x04, locked: false, boot: false, exec: None }
    }
}

struct Image {
    data: Vec<u8>,
    free: [[bool; SECTORS]; TRACKS],
}

impl Image {
    fn sector(&mut self, t: usize, s: usize) -> &mut [u8] {
        let o = (t * SECTORS + s) * SECTOR;
        &mut self.data[o..o + SECTOR]
    }

    /// Next free sector: outward from track 18, then inward from 16.
    fn alloc(&mut self) -> Option<(usize, usize)> {
        let order = (VTOC_TRACK + 1..TRACKS).chain((3..VTOC_TRACK).rev());
        for t in order {
            for s in (0..SECTORS).rev() {
                if self.free[t][s] {
                    self.free[t][s] = false;
                    return Some((t, s));
                }
            }
        }
        None
    }
}

/// The boot loader (assembled from `dos33_boot.rat`, loaded at $0800);
/// rat fills in the program's first page, its page count and its start.
const BOOT_LOADER: [u8; 244] = [
    0x01, 0xad, 0x99, 0x08, 0xd0, 0x28, 0xee, 0x99, 0x08, 0x8e, 0x9a, 0x08, 0x8a, 0x4a, 0x4a, 0x4a,
    0x4a, 0x09, 0xc0, 0x8d, 0x98, 0x08, 0xa9, 0x00, 0x85, 0x26, 0xad, 0xf0, 0x08, 0x85, 0x27, 0xa9,
    0x01, 0x85, 0x3d, 0xad, 0xf1, 0x08, 0xc9, 0x0f, 0x90, 0x1c, 0xa9, 0x0f, 0xb0, 0x18, 0xad, 0xf1,
    0x08, 0xd0, 0x03, 0x6c, 0xf2, 0x08, 0x20, 0x62, 0x08, 0xa9, 0x00, 0x85, 0x3d, 0xad, 0xf1, 0x08,
    0xc9, 0x10, 0x90, 0x02, 0xa9, 0x10, 0x8d, 0x9d, 0x08, 0xad, 0xf1, 0x08, 0x38, 0xed, 0x9d, 0x08,
    0x8d, 0xf1, 0x08, 0xa5, 0x3d, 0x18, 0x6d, 0x9d, 0x08, 0x8d, 0x00, 0x08, 0xae, 0x9a, 0x08, 0x6c,
    0x97, 0x08, 0xa0, 0x02, 0xad, 0x9b, 0x08, 0x29, 0x03, 0x8d, 0x9c, 0x08, 0xee, 0x9b, 0x08, 0xad,
    0x9b, 0x08, 0x29, 0x03, 0x0a, 0x0d, 0x9a, 0x08, 0xaa, 0xbd, 0x81, 0xc0, 0xa9, 0x56, 0x20, 0xa8,
    0xfc, 0xad, 0x9c, 0x08, 0x0a, 0x0d, 0x9a, 0x08, 0xaa, 0xbd, 0x80, 0xc0, 0xa9, 0x56, 0x20, 0xa8,
    0xfc, 0x88, 0xd0, 0xd0, 0xe6, 0x41, 0x60, 0x5c, 0xc6, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x60, 0x01, 0x00, 0x60,
];
const BOOT_LOAD: usize = 0xf0;
const BOOT_PAGES: usize = 0xf1;
const BOOT_START: usize = 0xf2;
/// Image sector (within the track) holding physical sector `p`.
const DOS_ORDER: [usize; SECTORS] = [0, 7, 14, 6, 13, 5, 12, 4, 11, 3, 10, 2, 9, 1, 8, 15];

/// Writes the loader and the boot copy of the program; returns the
/// number of tracks they take.
fn write_boot(img: &mut Image, load: u16, data: &[u8], exec: u16) -> Result<usize, String> {
    let base = load as usize & !0xff;
    if base < 0x0900 {
        return Err(format!("a booting disk needs the program at $0900 or above (it starts at ${load:04x}; the boot ROM uses $0200-$03ff, the loader $0800)"));
    }
    let mut bytes = vec![0; load as usize - base];
    bytes.extend_from_slice(data);
    let pages = bytes.len().div_ceil(SECTOR);
    if base + pages * SECTOR > 0xc000 {
        return Err(format!("a booting disk loads up to $bfff; the program ends at ${:04x}", base + bytes.len() - 1));
    }
    // track 0: sectors 1-15, then 16 a track
    let place = |i: usize| if i < 15 { (0, i + 1) } else { (1 + (i - 15) / 16, (i - 15) % 16) };
    let tracks = place(pages - 1).0 + 1;
    if tracks > VTOC_TRACK {
        return Err("the program is too big for a booting disk".into());
    }
    let mut loader = BOOT_LOADER;
    loader[BOOT_LOAD] = (base >> 8) as u8;
    loader[BOOT_PAGES] = pages as u8;
    loader[BOOT_START..BOOT_START + 2].copy_from_slice(&exec.to_le_bytes());
    img.sector(0, DOS_ORDER[0])[..loader.len()].copy_from_slice(&loader);
    for i in 0..pages {
        let (t, p) = place(i);
        let part = &bytes[i * SECTOR..((i + 1) * SECTOR).min(bytes.len())];
        img.sector(t, DOS_ORDER[p])[..part.len()].copy_from_slice(part);
    }
    Ok(tracks)
}

/// A DOS 3.3 image holding `data` as a binary file loading at `load`.
pub fn dsk_binary(load: u16, data: &[u8], o: &DskOptions) -> Result<Vec<u8>, String> {
    let mut img = Image { data: vec![0; TRACKS * SECTORS * SECTOR], free: [[true; SECTORS]; TRACKS] };
    let reserved = if o.boot { write_boot(&mut img, load, data, o.exec.unwrap_or(load))?.max(3) } else { 3 };
    for t in 0..reserved {
        img.free[t] = [false; SECTORS];
    }
    img.free[VTOC_TRACK] = [false; SECTORS];
    let mut file = load.to_le_bytes().to_vec();
    file.extend((data.len() as u16).to_le_bytes());
    file.extend(data);
    if data.len() > 0xffff {
        return Err("a DOS 3.3 binary file holds at most 64K".into());
    }
    let n = file.len().div_ceil(SECTOR);
    let lists = n.div_ceil(122).max(1);
    let mut list_secs = Vec::new();
    for _ in 0..lists {
        list_secs.push(img.alloc().ok_or("disk full")?);
    }
    let mut data_secs = Vec::new();
    for _ in 0..n {
        data_secs.push(img.alloc().ok_or("disk full")?);
    }
    for (i, &(t, s)) in list_secs.iter().enumerate() {
        let next = list_secs.get(i + 1).copied().unwrap_or((0, 0));
        let sec = img.sector(t, s);
        sec[1] = next.0 as u8;
        sec[2] = next.1 as u8;
        sec[5..7].copy_from_slice(&((i * 122) as u16).to_le_bytes());
        for (j, &(dt, ds)) in data_secs.iter().skip(i * 122).take(122).enumerate() {
            sec[0x0c + j * 2] = dt as u8;
            sec[0x0d + j * 2] = ds as u8;
        }
    }
    for (i, &(t, s)) in data_secs.iter().enumerate() {
        let part = &file[i * SECTOR..((i + 1) * SECTOR).min(file.len())];
        img.sector(t, s)[..part.len()].copy_from_slice(part);
    }
    // catalog: sectors 15..1 of track 17, linked
    for s in (1..SECTORS).rev() {
        let sec = img.sector(VTOC_TRACK, s);
        if s > 1 {
            sec[1] = VTOC_TRACK as u8;
            sec[2] = (s - 1) as u8;
        }
    }
    {
        let (lt, ls) = list_secs[0];
        let entry = &mut img.sector(VTOC_TRACK, 15)[0x0b..0x0b + 35];
        entry[0] = lt as u8;
        entry[1] = ls as u8;
        entry[2] = o.file_type | if o.locked { 0x80 } else { 0 };
        let mut name: Vec<u8> = o.name.to_ascii_uppercase().bytes().take(30).map(|b| b | 0x80).collect();
        name.resize(30, 0xa0);
        entry[3..33].copy_from_slice(&name);
        entry[33..35].copy_from_slice(&((n + lists) as u16).to_le_bytes());
    }
    // VTOC
    let free = img.free;
    let vtoc = img.sector(VTOC_TRACK, 0);
    vtoc[1] = VTOC_TRACK as u8;
    vtoc[2] = 15;
    vtoc[3] = 3;
    vtoc[6] = o.volume;
    vtoc[0x27] = 122;
    vtoc[0x30] = (VTOC_TRACK + 1) as u8;
    vtoc[0x31] = 1;
    vtoc[0x34] = TRACKS as u8;
    vtoc[0x35] = SECTORS as u8;
    vtoc[0x36..0x38].copy_from_slice(&(SECTOR as u16).to_le_bytes());
    for (t, secs) in free.iter().enumerate() {
        let mut bits = 0u16;
        for (s, &f) in secs.iter().enumerate() {
            if f {
                bits |= 1 << s;
            }
        }
        vtoc[0x38 + t * 4..0x3a + t * 4].copy_from_slice(&bits.to_be_bytes());
    }
    Ok(img.data)
}

/// The program (lowest to highest address) as a binary file on a DOS 3.3
/// disk.
pub fn dsk(chunks: &[Chunk], fill: u8, o: &DskOptions) -> Result<Vec<u8>, String> {
    let Some((lo, hi)) = extent(chunks) else { return Ok(Vec::new()) };
    if hi > 0x1_0000 {
        return Err(format!("code ends at ${hi:x}, beyond the 64K address space"));
    }
    dsk_binary(lo as u16, &flatten(chunks, lo, hi, fill), o)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn booting_disk() {
        let data: Vec<u8> = (0..5000).map(|i| i as u8).collect();
        let o = DskOptions { boot: true, exec: Some(0x6003), ..Default::default() };
        let img = dsk_binary(0x6000, &data, &o).unwrap();
        let sec = |t: usize, s: usize| &img[(t * 16 + s) * 256..(t * 16 + s + 1) * 256];
        let boot = sec(0, 0);
        assert_eq!(boot[0], 1, "the ROM reads sector 0 only");
        assert_eq!((boot[BOOT_LOAD], boot[BOOT_PAGES], boot[BOOT_START], boot[BOOT_START + 1]), (0x60, 20, 0x03, 0x60));
        // page 0 on physical sector 1, page 15 on track 1 physical 0
        assert_eq!(sec(0, DOS_ORDER[1])[..4], data[..4]);
        assert_eq!(sec(1, DOS_ORDER[0])[..4], data[15 * 256..15 * 256 + 4]);
        assert_eq!(sec(1, DOS_ORDER[4])[0], data[19 * 256]);
        let vtoc = sec(17, 0);
        assert_eq!(&vtoc[0x38 + 4..0x3c + 4], &[0, 0, 0, 0], "boot tracks used");
        assert!(dsk_binary(0x0803, &data, &o).is_err(), "below $0900");
    }

    #[test]
    fn catalog_and_vtoc() {
        let img = dsk_binary(0x2000, &[0x60; 300], &DskOptions { name: "Hello".into(), ..Default::default() }).unwrap();
        assert_eq!(img.len(), 143_360);
        let sec = |t: usize, s: usize| &img[(t * 16 + s) * 256..(t * 16 + s + 1) * 256];
        let vtoc = sec(17, 0);
        assert_eq!((vtoc[1], vtoc[2], vtoc[3], vtoc[6], vtoc[0x34], vtoc[0x35]), (17, 15, 3, 254, 35, 16));
        assert_eq!(&vtoc[0x38..0x3c], &[0, 0, 0, 0], "track 0 reserved");
        assert_eq!(&vtoc[0x38 + 20 * 4..0x3a + 20 * 4], &[0xff, 0xff], "track 20 free");
        let cat = sec(17, 15);
        assert_eq!((cat[1], cat[2]), (17, 14));
        let e = &cat[0x0b..0x0b + 35];
        assert_eq!(e[2], 0x04);
        assert_eq!(&e[3..8], b"\xc8\xc5\xcc\xcc\xcf");
        assert_eq!(e[8], 0xa0);
        assert_eq!(u16::from_le_bytes([e[33], e[34]]), 3, "list + 2 data sectors");
        let list = sec(e[0] as usize, e[1] as usize);
        let first = sec(list[0x0c] as usize, list[0x0d] as usize);
        assert_eq!(&first[..4], &[0x00, 0x20, 0x2c, 0x01]);
        assert_eq!(first[4], 0x60);
    }
}
