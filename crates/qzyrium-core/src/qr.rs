//! Pure-Rust ISO/IEC 18004 Byte-mode QR Code encoder (Versions 1–20, EC Level M with L fallback).

use std::fmt;

/// Maximum supported QR Code version.
const MAX_VERSION: u8 = 20;

/// Errors returned when encoding a QR code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QrError {
    /// Input payload was empty.
    Empty,
    /// Input payload exceeds Version 20 Level L Byte-mode capacity (858 bytes).
    TooLong,
}

impl fmt::Display for QrError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            QrError::Empty => f.write_str("QR payload cannot be empty"),
            QrError::TooLong => f.write_str("QR payload exceeds maximum capacity"),
        }
    }
}

impl std::error::Error for QrError {}

/// Error correction level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EcLevel {
    L,
    M,
}

impl EcLevel {
    /// 2-bit format information indicator per ISO/IEC 18004 Table 12.
    const fn format_bits(self) -> u8 {
        match self {
            EcLevel::L => 0b01,
            EcLevel::M => 0b00,
        }
    }
}

/// Error correction block specification from ISO/IEC 18004 Table 9.
#[derive(Debug, Clone, Copy)]
struct EcBlockSpec {
    ec_per_block: usize,
    g1_blocks: usize,
    g1_data_cw: usize,
    g2_blocks: usize,
    g2_data_cw: usize,
}

impl EcBlockSpec {
    const fn total_data_cw(self) -> usize {
        self.g1_blocks * self.g1_data_cw + self.g2_blocks * self.g2_data_cw
    }
}

/// ISO/IEC 18004 Table 9 entries for Versions 1–20, Error Correction Level L.
const EC_TABLE_L: [EcBlockSpec; 20] = [
    EcBlockSpec {
        ec_per_block: 7,
        g1_blocks: 1,
        g1_data_cw: 19,
        g2_blocks: 0,
        g2_data_cw: 0,
    }, // V1  (26)
    EcBlockSpec {
        ec_per_block: 10,
        g1_blocks: 1,
        g1_data_cw: 34,
        g2_blocks: 0,
        g2_data_cw: 0,
    }, // V2  (44)
    EcBlockSpec {
        ec_per_block: 15,
        g1_blocks: 1,
        g1_data_cw: 55,
        g2_blocks: 0,
        g2_data_cw: 0,
    }, // V3  (70)
    EcBlockSpec {
        ec_per_block: 20,
        g1_blocks: 1,
        g1_data_cw: 80,
        g2_blocks: 0,
        g2_data_cw: 0,
    }, // V4  (100)
    EcBlockSpec {
        ec_per_block: 26,
        g1_blocks: 1,
        g1_data_cw: 108,
        g2_blocks: 0,
        g2_data_cw: 0,
    }, // V5  (134)
    EcBlockSpec {
        ec_per_block: 18,
        g1_blocks: 2,
        g1_data_cw: 68,
        g2_blocks: 0,
        g2_data_cw: 0,
    }, // V6  (172)
    EcBlockSpec {
        ec_per_block: 20,
        g1_blocks: 2,
        g1_data_cw: 78,
        g2_blocks: 0,
        g2_data_cw: 0,
    }, // V7  (196)
    EcBlockSpec {
        ec_per_block: 24,
        g1_blocks: 2,
        g1_data_cw: 97,
        g2_blocks: 0,
        g2_data_cw: 0,
    }, // V8  (242)
    EcBlockSpec {
        ec_per_block: 30,
        g1_blocks: 2,
        g1_data_cw: 116,
        g2_blocks: 0,
        g2_data_cw: 0,
    }, // V9  (292)
    EcBlockSpec {
        ec_per_block: 18,
        g1_blocks: 2,
        g1_data_cw: 68,
        g2_blocks: 2,
        g2_data_cw: 69,
    }, // V10 (346)
    EcBlockSpec {
        ec_per_block: 20,
        g1_blocks: 4,
        g1_data_cw: 81,
        g2_blocks: 0,
        g2_data_cw: 0,
    }, // V11 (404)
    EcBlockSpec {
        ec_per_block: 24,
        g1_blocks: 2,
        g1_data_cw: 92,
        g2_blocks: 2,
        g2_data_cw: 93,
    }, // V12 (466)
    EcBlockSpec {
        ec_per_block: 26,
        g1_blocks: 4,
        g1_data_cw: 107,
        g2_blocks: 0,
        g2_data_cw: 0,
    }, // V13 (532)
    EcBlockSpec {
        ec_per_block: 30,
        g1_blocks: 3,
        g1_data_cw: 115,
        g2_blocks: 1,
        g2_data_cw: 116,
    }, // V14 (581)
    EcBlockSpec {
        ec_per_block: 22,
        g1_blocks: 5,
        g1_data_cw: 87,
        g2_blocks: 1,
        g2_data_cw: 88,
    }, // V15 (655)
    EcBlockSpec {
        ec_per_block: 24,
        g1_blocks: 5,
        g1_data_cw: 98,
        g2_blocks: 1,
        g2_data_cw: 99,
    }, // V16 (733)
    EcBlockSpec {
        ec_per_block: 28,
        g1_blocks: 1,
        g1_data_cw: 107,
        g2_blocks: 5,
        g2_data_cw: 108,
    }, // V17 (815)
    EcBlockSpec {
        ec_per_block: 30,
        g1_blocks: 5,
        g1_data_cw: 120,
        g2_blocks: 1,
        g2_data_cw: 121,
    }, // V18 (901)
    EcBlockSpec {
        ec_per_block: 28,
        g1_blocks: 3,
        g1_data_cw: 113,
        g2_blocks: 4,
        g2_data_cw: 114,
    }, // V19 (991)
    EcBlockSpec {
        ec_per_block: 28,
        g1_blocks: 3,
        g1_data_cw: 107,
        g2_blocks: 5,
        g2_data_cw: 108,
    }, // V20 (1085)
];

/// ISO/IEC 18004 Table 9 entries for Versions 1–20, Error Correction Level M.
const EC_TABLE_M: [EcBlockSpec; 20] = [
    EcBlockSpec {
        ec_per_block: 10,
        g1_blocks: 1,
        g1_data_cw: 16,
        g2_blocks: 0,
        g2_data_cw: 0,
    }, // V1  (26)
    EcBlockSpec {
        ec_per_block: 16,
        g1_blocks: 1,
        g1_data_cw: 28,
        g2_blocks: 0,
        g2_data_cw: 0,
    }, // V2  (44)
    EcBlockSpec {
        ec_per_block: 26,
        g1_blocks: 1,
        g1_data_cw: 44,
        g2_blocks: 0,
        g2_data_cw: 0,
    }, // V3  (70)
    EcBlockSpec {
        ec_per_block: 18,
        g1_blocks: 2,
        g1_data_cw: 32,
        g2_blocks: 0,
        g2_data_cw: 0,
    }, // V4  (100)
    EcBlockSpec {
        ec_per_block: 24,
        g1_blocks: 2,
        g1_data_cw: 43,
        g2_blocks: 0,
        g2_data_cw: 0,
    }, // V5  (134)
    EcBlockSpec {
        ec_per_block: 16,
        g1_blocks: 4,
        g1_data_cw: 27,
        g2_blocks: 0,
        g2_data_cw: 0,
    }, // V6  (172)
    EcBlockSpec {
        ec_per_block: 18,
        g1_blocks: 4,
        g1_data_cw: 31,
        g2_blocks: 0,
        g2_data_cw: 0,
    }, // V7  (196)
    EcBlockSpec {
        ec_per_block: 22,
        g1_blocks: 2,
        g1_data_cw: 38,
        g2_blocks: 2,
        g2_data_cw: 39,
    }, // V8  (242)
    EcBlockSpec {
        ec_per_block: 22,
        g1_blocks: 3,
        g1_data_cw: 36,
        g2_blocks: 2,
        g2_data_cw: 37,
    }, // V9  (292)
    EcBlockSpec {
        ec_per_block: 26,
        g1_blocks: 4,
        g1_data_cw: 43,
        g2_blocks: 1,
        g2_data_cw: 44,
    }, // V10 (346)
    EcBlockSpec {
        ec_per_block: 30,
        g1_blocks: 1,
        g1_data_cw: 50,
        g2_blocks: 4,
        g2_data_cw: 51,
    }, // V11 (404)
    EcBlockSpec {
        ec_per_block: 22,
        g1_blocks: 6,
        g1_data_cw: 36,
        g2_blocks: 2,
        g2_data_cw: 37,
    }, // V12 (466)
    EcBlockSpec {
        ec_per_block: 22,
        g1_blocks: 8,
        g1_data_cw: 37,
        g2_blocks: 1,
        g2_data_cw: 38,
    }, // V13 (532)
    EcBlockSpec {
        ec_per_block: 24,
        g1_blocks: 4,
        g1_data_cw: 40,
        g2_blocks: 5,
        g2_data_cw: 41,
    }, // V14 (581)
    EcBlockSpec {
        ec_per_block: 24,
        g1_blocks: 5,
        g1_data_cw: 41,
        g2_blocks: 5,
        g2_data_cw: 42,
    }, // V15 (655)
    EcBlockSpec {
        ec_per_block: 28,
        g1_blocks: 7,
        g1_data_cw: 45,
        g2_blocks: 3,
        g2_data_cw: 46,
    }, // V16 (733)
    EcBlockSpec {
        ec_per_block: 28,
        g1_blocks: 10,
        g1_data_cw: 46,
        g2_blocks: 1,
        g2_data_cw: 47,
    }, // V17 (815)
    EcBlockSpec {
        ec_per_block: 26,
        g1_blocks: 9,
        g1_data_cw: 43,
        g2_blocks: 4,
        g2_data_cw: 44,
    }, // V18 (901)
    EcBlockSpec {
        ec_per_block: 26,
        g1_blocks: 3,
        g1_data_cw: 44,
        g2_blocks: 11,
        g2_data_cw: 45,
    }, // V19 (991)
    EcBlockSpec {
        ec_per_block: 26,
        g1_blocks: 3,
        g1_data_cw: 41,
        g2_blocks: 13,
        g2_data_cw: 42,
    }, // V20 (1085)
];

/// Alignment pattern center coordinates per ISO/IEC 18004 Annex E (Versions 1–20).
fn alignment_coords(version: u8) -> &'static [usize] {
    match version {
        1 => &[],
        2 => &[6, 18],
        3 => &[6, 22],
        4 => &[6, 26],
        5 => &[6, 30],
        6 => &[6, 34],
        7 => &[6, 22, 38],
        8 => &[6, 24, 42],
        9 => &[6, 26, 46],
        10 => &[6, 28, 50],
        11 => &[6, 30, 54],
        12 => &[6, 32, 58],
        13 => &[6, 34, 62],
        14 => &[6, 26, 46, 66],
        15 => &[6, 26, 48, 70],
        16 => &[6, 26, 50, 74],
        17 => &[6, 30, 54, 78],
        18 => &[6, 30, 56, 82],
        19 => &[6, 30, 58, 86],
        20 => &[6, 34, 62, 90],
        _ => unreachable!(),
    }
}

const fn ec_spec(version: u8, level: EcLevel) -> EcBlockSpec {
    let idx = (version - 1) as usize;
    match level {
        EcLevel::L => EC_TABLE_L[idx],
        EcLevel::M => EC_TABLE_M[idx],
    }
}

const fn char_count_bits(version: u8) -> usize {
    if version <= 9 {
        8
    } else {
        16
    }
}

const fn byte_capacity(version: u8, level: EcLevel) -> usize {
    let total_bits = ec_spec(version, level).total_data_cw() * 8;
    (total_bits - 4 - char_count_bits(version)) / 8
}

/// Select the smallest version (1–20) fitting `data_len` bytes, preferring Level M and
/// falling back to Level L when the payload exceeds V20-M capacity.
fn select_version_and_ec(data_len: usize) -> Result<(u8, EcLevel), QrError> {
    for v in 1..=MAX_VERSION {
        if data_len <= byte_capacity(v, EcLevel::M) {
            return Ok((v, EcLevel::M));
        }
    }
    for v in 1..=MAX_VERSION {
        if data_len <= byte_capacity(v, EcLevel::L) {
            return Ok((v, EcLevel::L));
        }
    }
    Err(QrError::TooLong)
}

/// Encoded QR code matrix (row-major, `true` = dark module).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QrMatrix {
    pub version: u8,
    pub size: usize,
    pub modules: Vec<bool>,
}

impl QrMatrix {
    /// Returns whether module `(x, y)` is dark (`x` = column, `y` = row).
    pub fn get(&self, x: usize, y: usize) -> bool {
        self.modules[y * self.size + x]
    }

    /// Renders the QR matrix as a self-contained crisp SVG string with `quiet_zone` border modules.
    pub fn to_svg(&self, quiet_zone: usize) -> String {
        let dim = self.size + quiet_zone * 2;
        let mut path = String::new();
        for y in 0..self.size {
            let mut x = 0;
            while x < self.size {
                if self.get(x, y) {
                    let start = x;
                    while x < self.size && self.get(x, y) {
                        x += 1;
                    }
                    let run = x - start;
                    path.push_str(&format!(
                        "M{},{}h{}v1h-{}z",
                        start + quiet_zone,
                        y + quiet_zone,
                        run,
                        run
                    ));
                } else {
                    x += 1;
                }
            }
        }
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {dim} {dim}\" shape-rendering=\"crispEdges\"><rect width=\"{dim}\" height=\"{dim}\" fill=\"#ffffff\"/><path d=\"{path}\" fill=\"#000000\"/></svg>"
        )
    }
}

/// Builds a `clash://install-config?url=...&name=...` deep link with percent-encoded parameters.
pub fn build_clash_install_uri(url: &str, name: &str) -> String {
    format!(
        "clash://install-config?url={}&name={}",
        urlencoding::encode(url),
        urlencoding::encode(name)
    )
}

/// Encodes a UTF-8 string into a QR code matrix (Byte mode, EC M with L fallback).
pub fn encode_str(text: &str) -> Result<QrMatrix, QrError> {
    encode_bytes(text.as_bytes())
}

/// Encodes raw bytes into a QR code matrix (Byte mode, EC M with L fallback).
pub fn encode_bytes(data: &[u8]) -> Result<QrMatrix, QrError> {
    if data.is_empty() {
        return Err(QrError::Empty);
    }
    let (version, ec_level) = select_version_and_ec(data.len())?;
    let spec = ec_spec(version, ec_level);
    let data_codewords = build_data_codewords(data, version, spec.total_data_cw());
    let final_codewords = interleave_with_ecc(&data_codewords, spec);

    let size = 17 + 4 * version as usize;
    let mut modules = vec![false; size * size];
    let mut is_func = vec![false; size * size];

    place_function_patterns(version, size, &mut modules, &mut is_func);
    place_data_bits(size, &final_codewords, &mut modules, &is_func);

    // Evaluate all 8 mask patterns and select the lowest ISO penalty score.
    let mut best_penalty = u32::MAX;
    let mut best_modules = Vec::new();
    let mut candidate = vec![false; size * size];

    for mask in 0u8..8 {
        candidate.copy_from_slice(&modules);
        apply_mask(size, mask, &mut candidate, &is_func);
        place_format_info(size, ec_level, mask, &mut candidate);
        let penalty = compute_penalty(size, &candidate);
        if penalty < best_penalty {
            best_penalty = penalty;
            best_modules.clear();
            best_modules.extend_from_slice(&candidate);
        }
    }

    Ok(QrMatrix {
        version,
        size,
        modules: best_modules,
    })
}

// ── Bitstream & Reed-Solomon ECC ─────────────────────────────────────────────

struct BitBuf {
    bytes: Vec<u8>,
    bit_len: usize,
}

impl BitBuf {
    fn new(capacity_bytes: usize) -> Self {
        Self {
            bytes: Vec::with_capacity(capacity_bytes),
            bit_len: 0,
        }
    }

    fn push_bits(&mut self, value: u32, count: usize) {
        for i in (0..count).rev() {
            if self.bit_len & 7 == 0 {
                self.bytes.push(0);
            }
            let bit = ((value >> i) & 1) as u8;
            if bit != 0 {
                let last = self.bytes.len() - 1;
                self.bytes[last] |= 1 << (7 - (self.bit_len & 7));
            }
            self.bit_len += 1;
        }
    }
}

fn build_data_codewords(data: &[u8], version: u8, total_data_cw: usize) -> Vec<u8> {
    let mut buf = BitBuf::new(total_data_cw);
    // Byte mode indicator (0100) + character count indicator
    buf.push_bits(0b0100, 4);
    buf.push_bits(data.len() as u32, char_count_bits(version));
    for &b in data {
        buf.push_bits(b as u32, 8);
    }
    // Terminator (up to 4 zero bits)
    let capacity_bits = total_data_cw * 8;
    let terminator = (capacity_bits - buf.bit_len).min(4);
    buf.push_bits(0, terminator);
    // Pad to next byte boundary
    let rem = buf.bit_len & 7;
    if rem != 0 {
        buf.push_bits(0, 8 - rem);
    }
    // Alternating pad bytes 0xEC, 0x11
    let mut toggle = false;
    while buf.bytes.len() < total_data_cw {
        buf.bytes.push(if toggle { 0x11 } else { 0xEC });
        toggle = !toggle;
    }
    buf.bytes
}

struct GfTables {
    exp: [u8; 512],
    log: [u8; 256],
}

const GF: GfTables = {
    let mut exp = [0u8; 512];
    let mut log = [0u8; 256];
    let mut v = 1u16;
    let mut i = 0usize;
    while i < 255 {
        exp[i] = v as u8;
        exp[i + 255] = v as u8;
        log[v as usize] = i as u8;
        v <<= 1;
        if v >= 256 {
            v ^= 0x11D;
        }
        i += 1;
    }
    exp[510] = exp[0];
    exp[511] = exp[1];
    GfTables { exp, log }
};

#[inline]
fn gf_mul(a: u8, b: u8) -> u8 {
    if a == 0 || b == 0 {
        0
    } else {
        GF.exp[GF.log[a as usize] as usize + GF.log[b as usize] as usize]
    }
}

fn rs_generator(ec_len: usize) -> Vec<u8> {
    let mut g = vec![1u8];
    for &factor in GF.exp.iter().take(ec_len) {
        let mut next = vec![0u8; g.len() + 1];
        for (j, &c) in g.iter().enumerate() {
            next[j] ^= c;
            next[j + 1] ^= gf_mul(c, factor);
        }
        g = next;
    }
    g
}

fn rs_remainder(data: &[u8], gen: &[u8], ec_len: usize) -> Vec<u8> {
    let mut rem = vec![0u8; data.len() + ec_len];
    rem[..data.len()].copy_from_slice(data);
    for i in 0..data.len() {
        let lead = rem[i];
        if lead != 0 {
            for (j, &coeff) in gen.iter().enumerate() {
                rem[i + j] ^= gf_mul(coeff, lead);
            }
        }
    }
    rem[data.len()..].to_vec()
}

fn interleave_with_ecc(data: &[u8], spec: EcBlockSpec) -> Vec<u8> {
    let gen = rs_generator(spec.ec_per_block);
    let num_blocks = spec.g1_blocks + spec.g2_blocks;
    let mut data_blocks = Vec::with_capacity(num_blocks);
    let mut ecc_blocks = Vec::with_capacity(num_blocks);

    let mut offset = 0usize;
    for _ in 0..spec.g1_blocks {
        let block = &data[offset..offset + spec.g1_data_cw];
        ecc_blocks.push(rs_remainder(block, &gen, spec.ec_per_block));
        data_blocks.push(block);
        offset += spec.g1_data_cw;
    }
    for _ in 0..spec.g2_blocks {
        let block = &data[offset..offset + spec.g2_data_cw];
        ecc_blocks.push(rs_remainder(block, &gen, spec.ec_per_block));
        data_blocks.push(block);
        offset += spec.g2_data_cw;
    }

    let max_data_cw = spec.g1_data_cw.max(spec.g2_data_cw);
    let mut out = Vec::with_capacity(data.len() + num_blocks * spec.ec_per_block);
    for col in 0..max_data_cw {
        for block in &data_blocks {
            if col < block.len() {
                out.push(block[col]);
            }
        }
    }
    for col in 0..spec.ec_per_block {
        for ecc in &ecc_blocks {
            out.push(ecc[col]);
        }
    }
    out
}

// ── Function Patterns, Format/Version Info, Placement & Masking ──────────────

#[inline]
fn set_func(
    modules: &mut [bool],
    is_func: &mut [bool],
    size: usize,
    x: usize,
    y: usize,
    dark: bool,
) {
    let idx = y * size + x;
    modules[idx] = dark;
    is_func[idx] = true;
}

fn place_finder_with_separator(
    modules: &mut [bool],
    is_func: &mut [bool],
    size: usize,
    ox: isize,
    oy: isize,
) {
    for dy in -1isize..=7 {
        for dx in -1isize..=7 {
            let x = ox + dx;
            let y = oy + dy;
            if x < 0 || y < 0 || x >= size as isize || y >= size as isize {
                continue;
            }
            let dark = if (0..=6).contains(&dx) && (0..=6).contains(&dy) {
                let border = dx == 0 || dx == 6 || dy == 0 || dy == 6;
                let center = (2..=4).contains(&dx) && (2..=4).contains(&dy);
                border || center
            } else {
                false
            };
            set_func(modules, is_func, size, x as usize, y as usize, dark);
        }
    }
}

fn place_alignment(modules: &mut [bool], is_func: &mut [bool], size: usize, cx: usize, cy: usize) {
    for dy in -2isize..=2 {
        for dx in -2isize..=2 {
            let x = (cx as isize + dx) as usize;
            let y = (cy as isize + dy) as usize;
            let dark = dx.abs().max(dy.abs()) != 1;
            set_func(modules, is_func, size, x, y, dark);
        }
    }
}

fn place_function_patterns(version: u8, size: usize, modules: &mut [bool], is_func: &mut [bool]) {
    // 3× finder patterns + separators
    place_finder_with_separator(modules, is_func, size, 0, 0);
    place_finder_with_separator(modules, is_func, size, size as isize - 7, 0);
    place_finder_with_separator(modules, is_func, size, 0, size as isize - 7);

    // Alignment patterns (skipping the three finder-overlapping corners)
    let coords = alignment_coords(version);
    for (iy, &cy) in coords.iter().enumerate() {
        for (ix, &cx) in coords.iter().enumerate() {
            let is_tl = ix == 0 && iy == 0;
            let is_tr = ix == coords.len() - 1 && iy == 0;
            let is_bl = ix == 0 && iy == coords.len() - 1;
            if is_tl || is_tr || is_bl {
                continue;
            }
            place_alignment(modules, is_func, size, cx, cy);
        }
    }

    // Timing patterns (row 6 and col 6)
    for i in 8..(size - 8) {
        let dark = i % 2 == 0;
        set_func(modules, is_func, size, i, 6, dark);
        set_func(modules, is_func, size, 6, i, dark);
    }

    // Reserve format information modules (actual values written per mask)
    for i in 0..=5 {
        set_func(modules, is_func, size, 8, i, false);
        set_func(modules, is_func, size, i, 8, false);
    }
    set_func(modules, is_func, size, 8, 7, false);
    set_func(modules, is_func, size, 8, 8, false);
    set_func(modules, is_func, size, 7, 8, false);
    for i in 0..8 {
        set_func(modules, is_func, size, size - 1 - i, 8, false);
    }
    for i in 0..7 {
        set_func(modules, is_func, size, 8, size - 1 - i, false);
    }

    // Fixed dark module at (col = 8, row = 4*V + 9 = size - 8)
    set_func(modules, is_func, size, 8, size - 8, true);

    // Version information BCH(18, 6) for Versions 7–20
    if version >= 7 {
        let bits = version_info_bits(version);
        for i in 0..18usize {
            let dark = ((bits >> i) & 1) != 0;
            let a = size - 11 + (i % 3);
            let b = i / 3;
            set_func(modules, is_func, size, a, b, dark);
            set_func(modules, is_func, size, b, a, dark);
        }
    }
}

fn format_info_bits(ec: EcLevel, mask: u8) -> u16 {
    let data = ((ec.format_bits() as u32) << 3) | (mask as u32 & 0x7);
    let mut rem = data << 10;
    for i in (10..=14).rev() {
        if (rem & (1 << i)) != 0 {
            rem ^= 0x537 << (i - 10);
        }
    }
    (((data << 10) | rem) ^ 0x5412) as u16
}

fn version_info_bits(version: u8) -> u32 {
    let data = version as u32;
    let mut rem = data << 12;
    for i in (12..=17).rev() {
        if (rem & (1 << i)) != 0 {
            rem ^= 0x1F25 << (i - 12);
        }
    }
    (data << 12) | rem
}

fn place_format_info(size: usize, ec: EcLevel, mask: u8, modules: &mut [bool]) {
    let bits = format_info_bits(ec, mask);
    let bit = |i: usize| ((bits >> i) & 1) != 0;

    // Copy 1 (around top-left finder)
    for i in 0..=5 {
        modules[i * size + 8] = bit(i);
    }
    modules[7 * size + 8] = bit(6);
    modules[8 * size + 8] = bit(7);
    modules[8 * size + 7] = bit(8);
    for i in 9..15 {
        modules[8 * size + (14 - i)] = bit(i);
    }

    // Copy 2 (top-right and bottom-left)
    for i in 0..8 {
        modules[8 * size + (size - 1 - i)] = bit(i);
    }
    for i in 8..15 {
        modules[(size - 15 + i) * size + 8] = bit(i);
    }
}

fn place_data_bits(size: usize, codewords: &[u8], modules: &mut [bool], is_func: &[bool]) {
    let total_bits = codewords.len() * 8;
    let mut bit_idx = 0usize;
    let mut right = size as isize - 1;
    while right >= 1 {
        if right == 6 {
            right -= 1; // skip vertical timing column
        }
        let upward = ((right + 1) & 2) == 0;
        for step in 0..size {
            let y = if upward { size - 1 - step } else { step };
            for dx in 0..2 {
                let x = (right - dx) as usize;
                let idx = y * size + x;
                if !is_func[idx] {
                    let dark = if bit_idx < total_bits {
                        ((codewords[bit_idx >> 3] >> (7 - (bit_idx & 7))) & 1) != 0
                    } else {
                        false
                    };
                    modules[idx] = dark;
                    bit_idx += 1;
                }
            }
        }
        right -= 2;
    }
}

#[inline]
fn mask_bit(mask: u8, x: usize, y: usize) -> bool {
    match mask {
        0 => (x + y).is_multiple_of(2),
        1 => y.is_multiple_of(2),
        2 => x.is_multiple_of(3),
        3 => (x + y).is_multiple_of(3),
        4 => (x / 3 + y / 2).is_multiple_of(2),
        5 => (x * y) % 2 + (x * y) % 3 == 0,
        6 => ((x * y) % 2 + (x * y) % 3).is_multiple_of(2),
        7 => ((x + y) % 2 + (x * y) % 3).is_multiple_of(2),
        _ => unreachable!(),
    }
}

fn apply_mask(size: usize, mask: u8, modules: &mut [bool], is_func: &[bool]) {
    for y in 0..size {
        for x in 0..size {
            let idx = y * size + x;
            if !is_func[idx] && mask_bit(mask, x, y) {
                modules[idx] = !modules[idx];
            }
        }
    }
}

// ── ISO/IEC 18004 Penalty Scoring (N1–N4) ────────────────────────────────────

fn compute_penalty(size: usize, modules: &[bool]) -> u32 {
    let mut penalty = 0u32;

    // N1: 5+ consecutive modules of the same color in rows and columns
    // N3: finder-like 1:1:3:1:1 patterns bordered by 4 light modules on either side
    const PATTERN_A: u16 = 0b000_0101_1101;
    const PATTERN_B: u16 = 0b101_1101_0000;
    const MASK_11: u16 = 0x7FF;

    for i in 0..size {
        // Horizontal scan
        let mut run_color = modules[i * size];
        let mut run_len = 1u32;
        let mut window = 0u16; // padded with 4 leading light bits
        for x in 0..size {
            let c = modules[i * size + x];
            if x > 0 {
                if c == run_color {
                    run_len += 1;
                } else {
                    if run_len >= 5 {
                        penalty += 3 + (run_len - 5);
                    }
                    run_color = c;
                    run_len = 1;
                }
            }
            window = ((window << 1) | c as u16) & MASK_11;
            if x >= 6 && (window == PATTERN_A || window == PATTERN_B) {
                penalty += 40;
            }
        }
        if run_len >= 5 {
            penalty += 3 + (run_len - 5);
        }
        // Check trailing 4 virtual light bits for N3
        for _ in 0..4 {
            window = (window << 1) & MASK_11;
            if window == PATTERN_A || window == PATTERN_B {
                penalty += 40;
            }
        }

        // Vertical scan
        let mut run_color = modules[i];
        let mut run_len = 1u32;
        let mut window = 0u16;
        for y in 0..size {
            let c = modules[y * size + i];
            if y > 0 {
                if c == run_color {
                    run_len += 1;
                } else {
                    if run_len >= 5 {
                        penalty += 3 + (run_len - 5);
                    }
                    run_color = c;
                    run_len = 1;
                }
            }
            window = ((window << 1) | c as u16) & MASK_11;
            if y >= 6 && (window == PATTERN_A || window == PATTERN_B) {
                penalty += 40;
            }
        }
        if run_len >= 5 {
            penalty += 3 + (run_len - 5);
        }
        for _ in 0..4 {
            window = (window << 1) & MASK_11;
            if window == PATTERN_A || window == PATTERN_B {
                penalty += 40;
            }
        }
    }

    // N2: 2×2 blocks of same color
    for y in 0..(size - 1) {
        let row = y * size;
        let next = (y + 1) * size;
        for x in 0..(size - 1) {
            let c = modules[row + x];
            if c == modules[row + x + 1] && c == modules[next + x] && c == modules[next + x + 1] {
                penalty += 3;
            }
        }
    }

    // N4: dark module ratio deviation from 50%
    let dark = modules.iter().filter(|&&m| m).count();
    let total = modules.len();
    let k = (dark * 20).abs_diff(total * 10) / total;
    penalty += (k as u32) * 10;

    penalty
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_finder_at(qr: &QrMatrix, ox: usize, oy: usize) {
        for dy in 0..7 {
            for dx in 0..7 {
                let border = dx == 0 || dx == 6 || dy == 0 || dy == 6;
                let center = (2..=4).contains(&dx) && (2..=4).contains(&dy);
                let expected = border || center;
                assert_eq!(
                    qr.get(ox + dx, oy + dy),
                    expected,
                    "finder mismatch at ({}, {}) for origin ({}, {})",
                    ox + dx,
                    oy + dy,
                    ox,
                    oy
                );
            }
        }
    }

    fn assert_structural_invariants(qr: &QrMatrix) {
        let expected_size = 17 + 4 * qr.version as usize;
        assert_eq!(qr.size, expected_size);
        assert_eq!(qr.modules.len(), expected_size * expected_size);

        // 3× finder patterns
        assert_finder_at(qr, 0, 0);
        assert_finder_at(qr, qr.size - 7, 0);
        assert_finder_at(qr, 0, qr.size - 7);

        // Dark module at (col = 8, row = size - 8 = 4*V + 9)
        assert!(qr.get(8, qr.size - 8));
        assert_eq!(qr.size - 8, 4 * qr.version as usize + 9);

        // Timing patterns alternate dark/light on row 6 and col 6
        for i in 8..(qr.size - 8) {
            let expected = i % 2 == 0;
            assert_eq!(qr.get(i, 6), expected, "row timing mismatch at x={i}");
            assert_eq!(qr.get(6, i), expected, "col timing mismatch at y={i}");
        }
    }

    #[test]
    fn ec_tables_match_geometry_codeword_counts() {
        for v in 1..=MAX_VERSION {
            let size = 17 + 4 * v as usize;
            let mut modules = vec![false; size * size];
            let mut is_func = vec![false; size * size];
            place_function_patterns(v, size, &mut modules, &mut is_func);
            let data_ec_modules = is_func.iter().filter(|&&f| !f).count();
            let geom_cw = data_ec_modules / 8;

            for level in [EcLevel::L, EcLevel::M] {
                let s = ec_spec(v, level);
                let table_cw = s.g1_blocks * (s.g1_data_cw + s.ec_per_block)
                    + s.g2_blocks * (s.g2_data_cw + s.ec_per_block);
                assert_eq!(
                    table_cw, geom_cw,
                    "V{v} {level:?} codeword count mismatch: table={table_cw} geom={geom_cw}"
                );
            }
        }
    }

    #[test]
    fn known_format_and_version_bch_vectors() {
        // ISO/IEC 18004 standard format info vectors
        assert_eq!(format_info_bits(EcLevel::L, 0), 0x77C4);
        assert_eq!(format_info_bits(EcLevel::M, 0), 0x5412);
        // ISO/IEC 18004 standard Version 7 version info vector
        assert_eq!(version_info_bits(7), 0x07C94);
    }

    #[test]
    fn encodes_versions_1_2_7_10_15() {
        let v1 = encode_str("hello").unwrap();
        assert_eq!(v1.version, 1);
        assert_structural_invariants(&v1);

        let v2_payload = "a".repeat(20);
        let v2 = encode_str(&v2_payload).unwrap();
        assert_eq!(v2.version, 2);
        assert_structural_invariants(&v2);

        // V7-M holds 122 bytes (V6-M holds 106 bytes)
        let v7_payload = format!("https://example.com/sub/{}", "x".repeat(90));
        let v7 = encode_str(&v7_payload).unwrap();
        assert_eq!(v7.version, 7);
        assert_structural_invariants(&v7);
        // Verify version info bits written to both corners
        let v7_bits = version_info_bits(7);
        for i in 0..18usize {
            let expected = ((v7_bits >> i) & 1) != 0;
            let a = v7.size - 11 + (i % 3);
            let b = i / 3;
            assert_eq!(v7.get(a, b), expected);
            assert_eq!(v7.get(b, a), expected);
        }

        // V10-M holds 213 bytes (V9-M holds 180 bytes)
        let v10_payload = format!("https://example.com/sub?token={}", "a".repeat(170));
        let v10 = encode_str(&v10_payload).unwrap();
        assert_eq!(v10.version, 10);
        assert_structural_invariants(&v10);

        // V15-M holds 412 bytes (V14-M holds 362 bytes)
        let v15_payload = format!("https://example.com/sub?token={}", "b".repeat(350));
        let v15 = encode_str(&v15_payload).unwrap();
        assert_eq!(v15.version, 15);
        assert_structural_invariants(&v15);
    }

    #[test]
    fn svg_output_is_well_formed() {
        let qr = encode_str("hello").unwrap();
        let svg = qr.to_svg(4);
        assert!(svg.starts_with("<svg "));
        assert!(svg.contains("viewBox=\"0 0 29 29\""));
        assert!(svg.contains("<rect width=\"29\" height=\"29\" fill=\"#ffffff\"/>"));
        assert!(svg.contains("<path d=\"M"));
        assert!(svg.ends_with("</svg>"));
    }

    #[test]
    fn empty_and_oversized_payloads_error() {
        assert_eq!(encode_bytes(&[]), Err(QrError::Empty));
        assert_eq!(encode_str(""), Err(QrError::Empty));
        let max_v20_l = vec![b'x'; byte_capacity(20, EcLevel::L)];
        assert_eq!(encode_bytes(&max_v20_l).unwrap().version, 20);
        let too_long = vec![b'x'; byte_capacity(20, EcLevel::L) + 1];
        assert_eq!(encode_bytes(&too_long), Err(QrError::TooLong));
    }

    #[test]
    fn fallback_to_level_l_between_v20_m_and_l() {
        let len = byte_capacity(20, EcLevel::M) + 10;
        let (v, ec) = select_version_and_ec(len).unwrap();
        assert_eq!(ec, EcLevel::L);
        let qr = encode_bytes(&vec![b'u'; len]).unwrap();
        assert_eq!(qr.version, v);
        assert_structural_invariants(&qr);

        let v20_l_len = byte_capacity(19, EcLevel::L) + 1;
        let (v20, ec20) = select_version_and_ec(v20_l_len).unwrap();
        assert_eq!((v20, ec20), (20, EcLevel::L));
        let qr20 = encode_bytes(&vec![b'z'; v20_l_len]).unwrap();
        assert_eq!(qr20.version, 20);
        assert_structural_invariants(&qr20);
    }

    #[test]
    fn build_clash_install_uri_encodes_reserved_and_cyrillic() {
        let uri = build_clash_install_uri(
            "https://sub.example.com/api?token=abc&flag=1",
            "Мой VPN Профиль",
        );
        assert_eq!(
            uri,
            "clash://install-config?url=https%3A%2F%2Fsub.example.com%2Fapi%3Ftoken%3Dabc%26flag%3D1&name=%D0%9C%D0%BE%D0%B9%20VPN%20%D0%9F%D1%80%D0%BE%D1%84%D0%B8%D0%BB%D1%8C"
        );
    }
}
