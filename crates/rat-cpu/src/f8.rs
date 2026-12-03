//! Fairchild F8 (3850: Channel F, Saba Videoplay) with the mnemonics of
//! Fairchild's *F8 Guide to Programming*.
//!
//! Opcodes as in `mimic/crates/cpu-f8/src/disasm.rs`. A scratchpad
//! operand is a register number 0 to 11, one of the names `J` (9), `HU`
//! (10), `HL` (11), or `S`, `I`, `D`: the register ISAR points at, ISAR
//! left alone, incremented or decremented. The branches on a single flag
//! have their short names (`BP`, `BC`, `BZ`, `BM`, `BNC`, `BNZ`, `BNO`);
//! `BT mask,target` and `BF test,target` take any other. A displacement
//! counts from its own address. Words (`DCI`, `PI`, `JMP`) have their
//! upper byte first. The opcodes without an instruction (`$2D`..`$2F`,
//! `$A2`, `$A3`, `$B2`, `$B3` and the scratchpad operand 15) are never
//! produced and disassemble as data.

use std::ops::Range;

use rat_core::{Endian, Token};

use crate::util::*;
use crate::{Cpu, CpuInfo, CpuState, OperandCtx};

const IMPLIED: [(&str, u8); 19] = [
    ("pk", 0x0c),
    ("lm", 0x16),
    ("st", 0x17),
    ("com", 0x18),
    ("lnk", 0x19),
    ("di", 0x1a),
    ("ei", 0x1b),
    ("pop", 0x1c),
    ("inc", 0x1f),
    ("nop", 0x2b),
    ("xdc", 0x2c),
    ("clr", 0x70),
    ("am", 0x88),
    ("amd", 0x89),
    ("nm", 0x8a),
    ("om", 0x8b),
    ("xm", 0x8c),
    ("cm", 0x8d),
    ("adc", 0x8e),
];
/// Instructions with a byte: a value or a port.
const IMM: [(&str, u8); 8] = [("li", 0x20), ("ni", 0x21), ("oi", 0x22), ("xi", 0x23), ("ai", 0x24), ("ci", 0x25), ("in", 0x26), ("out", 0x27)];
/// Instructions with a 16-bit address.
const ADDR: [(&str, u8); 3] = [("pi", 0x28), ("jmp", 0x29), ("dci", 0x2a)];
/// Instructions on a scratchpad register.
const SCRATCH: [(&str, u8); 5] = [("ds", 0x30), ("as", 0xc0), ("asd", 0xd0), ("xs", 0xe0), ("ns", 0xf0)];
/// Branches on one test: the opcode with its test.
const BRANCH: [(&str, u8); 9] = [
    ("bp", 0x81),
    ("bc", 0x82),
    ("bz", 0x84),
    ("br7", 0x8f),
    ("br", 0x90),
    ("bm", 0x91),
    ("bnc", 0x92),
    ("bnz", 0x94),
    ("bno", 0x98),
];
/// The loads between the registers that are not `LR A,r` or `LR r,A`.
const LR: [(&str, &str, u8); 19] = [
    ("a", "ku", 0x00),
    ("a", "kl", 0x01),
    ("a", "qu", 0x02),
    ("a", "ql", 0x03),
    ("ku", "a", 0x04),
    ("kl", "a", 0x05),
    ("qu", "a", 0x06),
    ("ql", "a", 0x07),
    ("k", "p", 0x08),
    ("p", "k", 0x09),
    ("a", "is", 0x0a),
    ("is", "a", 0x0b),
    ("p0", "q", 0x0d),
    ("q", "dc", 0x0e),
    ("dc", "q", 0x0f),
    ("dc", "h", 0x10),
    ("h", "dc", 0x11),
    ("w", "j", 0x1d),
    ("j", "w", 0x1e),
];
const OTHER: [&str; 10] = ["lr", "sr", "sl", "lisu", "lisl", "lis", "ins", "outs", "bt", "bf"];

pub struct F8 {
    mnemonics: Vec<String>,
}

impl F8 {
    pub fn new() -> F8 {
        let mut m: Vec<String> = Vec::new();
        m.extend(IMPLIED.iter().chain(&IMM).chain(&ADDR).chain(&SCRATCH).chain(&BRANCH).map(|x| x.0.to_owned()));
        m.extend(OTHER.iter().map(|x| (*x).to_owned()));
        m.sort();
        m.dedup();
        F8 { mnemonics: m }
    }
}

impl Default for F8 {
    fn default() -> Self {
        Self::new()
    }
}

/// The name of a scratchpad operand that has one.
fn scratch_name(n: u8) -> Option<&'static str> {
    Some(match n {
        9 => "j",
        10 => "hu",
        11 => "hl",
        12 => "s",
        13 => "i",
        14 => "d",
        _ => return None,
    })
}

fn ident(toks: &[Token], r: &Range<usize>) -> Option<String> {
    single_ident(toks, r).map(str::to_ascii_lowercase)
}

/// A scratchpad operand: 0 to 14.
fn scratch(ctx: &mut dyn OperandCtx, toks: &[Token], r: &Range<usize>) -> Result<u8, String> {
    if let Some(name) = ident(toks, r) {
        if let Some(n) = (9..=14).find(|&n| scratch_name(n) == Some(name.as_str())) {
            return Ok(n);
        }
    }
    let n = eval(ctx, r)?;
    Ok(fit(ctx, n, 0, 14, 4, "scratchpad register") as u8)
}

/// The names a register of `LR` also goes by.
fn lr_reg(name: &str) -> &str {
    match name {
        "isar" => "is",
        "pc0" => "p0",
        "pc1" => "p",
        "dc0" => "dc",
        n => n,
    }
}

impl Cpu for F8 {
    fn info(&self) -> CpuInfo {
        CpuInfo {
            id: "f8",
            aliases: &["3850", "f3850", "mk3850"],
            description: "Fairchild F8 (Channel F, Saba Videoplay), Fairchild mnemonics",
            endian: "big",
            addr_bits: 16,
        }
    }

    fn endian(&self) -> Endian {
        Endian::Big
    }

    fn has_mnemonic(&self, m: &str) -> bool {
        self.mnemonics.binary_search(&m.to_ascii_lowercase()).is_ok()
    }

    fn mnemonics(&self) -> Vec<String> {
        self.mnemonics.clone()
    }

    fn assemble(&self, mnemonic: &str, _suffix: Option<&str>, ctx: &mut dyn OperandCtx, _st: &CpuState) -> Result<Vec<u8>, String> {
        let m = mnemonic.to_ascii_lowercase();
        let m = m.as_str();
        let toks = ctx.toks().to_vec();
        let parts = commas(&toks);
        let need = |n: usize| {
            if parts.len() == n {
                Ok(())
            } else {
                Err(format!("`{m}` takes {n} operand{}", if n == 1 { "" } else { "s" }))
            }
        };
        let small = |ctx: &mut dyn OperandCtx, r: &Range<usize>, hi: i64, bits: u32, what: &str| -> Result<u8, String> {
            let n = eval(ctx, r)?;
            Ok(fit(ctx, n, 0, hi, bits, what) as u8)
        };
        // a displacement counts from its own address, the byte after the opcode
        let branch = |ctx: &mut dyn OperandCtx, op: u8, r: &Range<usize>| -> Result<Vec<u8>, String> {
            let target = eval(ctx, r)?;
            let next = i64::from(ctx.pc()) + 1;
            Ok(vec![op, rel(ctx, target, next, 8) as u8])
        };
        if let Some(&(_, op)) = IMPLIED.iter().find(|x| x.0 == m) {
            need(0)?;
            return Ok(vec![op]);
        }
        if let Some(&(_, op)) = IMM.iter().find(|x| x.0 == m) {
            need(1)?;
            let n = eval(ctx, &parts[0])?;
            return Ok(vec![op, fit(ctx, n, -128, 255, 8, "byte value") as u8]);
        }
        if let Some(&(_, op)) = ADDR.iter().find(|x| x.0 == m) {
            need(1)?;
            let n = eval(ctx, &parts[0])?;
            let w = be16(fit(ctx, n, -32768, 65535, 16, "word value"));
            return Ok(vec![op, w[0], w[1]]);
        }
        if let Some(&(_, op)) = SCRATCH.iter().find(|x| x.0 == m) {
            need(1)?;
            return Ok(vec![op | scratch(ctx, &toks, &parts[0])?]);
        }
        if let Some(&(_, op)) = BRANCH.iter().find(|x| x.0 == m) {
            need(1)?;
            return branch(ctx, op, &parts[0]);
        }
        Ok(match m {
            "lr" => {
                need(2)?;
                let (d, s) = (ident(&toks, &parts[0]), ident(&toks, &parts[1]));
                if let (Some(d), Some(s)) = (&d, &s) {
                    if let Some(&(_, _, op)) = LR.iter().find(|x| x.0 == lr_reg(d) && x.1 == lr_reg(s)) {
                        return Ok(vec![op]);
                    }
                }
                if d.as_deref() == Some("a") {
                    vec![0x40 | scratch(ctx, &toks, &parts[1])?]
                } else if s.as_deref() == Some("a") {
                    vec![0x50 | scratch(ctx, &toks, &parts[0])?]
                } else {
                    return Err("`lr` loads A from or to a scratchpad register, or one of: A,KU A,KL A,QU A,QL KU,A KL,A QU,A QL,A K,P P,K A,IS IS,A P0,Q Q,DC DC,Q DC,H H,DC W,J J,W".into());
                }
            }
            "sr" | "sl" => {
                need(1)?;
                let n = eval(ctx, &parts[0])?;
                let four = match n.value {
                    1 => 0,
                    4 => 2,
                    _ if !n.known => 0,
                    v => return Err(format!("`{m}` shifts by 1 or 4, not by {v}")),
                };
                vec![if m == "sr" { 0x12 } else { 0x13 } + four]
            }
            "lisu" | "lisl" => {
                need(1)?;
                vec![if m == "lisu" { 0x60 } else { 0x68 } | small(ctx, &parts[0], 7, 3, "ISAR digit")?]
            }
            "lis" => {
                need(1)?;
                vec![0x70 | small(ctx, &parts[0], 15, 4, "short value")?]
            }
            "ins" | "outs" => {
                need(1)?;
                let n = eval(ctx, &parts[0])?;
                if n.known && (n.value == 2 || n.value == 3) {
                    let long = if m == "ins" { "in" } else { "out" };
                    return Err(format!("`{m}` has no port {}: ports 0, 1 and 4 to 15 (`{long}` takes any)", n.value));
                }
                vec![if m == "ins" { 0xa0 } else { 0xb0 } | fit(ctx, n, 0, 15, 4, "port") as u8]
            }
            "bt" => {
                need(2)?;
                let t = small(ctx, &parts[0], 7, 3, "test mask")?;
                return branch(ctx, 0x80 | t, &parts[1]);
            }
            "bf" => {
                need(2)?;
                let t = small(ctx, &parts[0], 15, 4, "test")?;
                return branch(ctx, 0x90 | t, &parts[1]);
            }
            _ => return Err(format!("unknown instruction `{m}`")),
        })
    }

    fn disassemble(&self, bytes: &[u8], addr: u32, _st: &CpuState) -> Option<(usize, String)> {
        let op = *bytes.first()?;
        let low = op & 0x0f;
        // a scratchpad operand: its name, else its number
        let reg = || -> Option<String> {
            match low {
                15 => None,
                n => Some(scratch_name(n).map_or_else(|| n.to_string(), str::to_owned)),
            }
        };
        let d8 = || bytes.get(1).map(|&b| hex(u32::from(b), 2));
        let a16 = || Some(hex(u32::from(*bytes.get(1)?) << 8 | u32::from(*bytes.get(2)?), 4));
        let target = || bytes.get(1).map(|&b| hex((addr + 1).wrapping_add(b as i8 as u32) & 0xffff, 4));
        if let Some(&(m, _)) = IMPLIED.iter().find(|x| x.1 == op) {
            return Some((1, m.to_owned()));
        }
        if let Some(&(d, s, _)) = LR.iter().find(|x| x.2 == op) {
            return Some((1, format!("lr {d},{s}")));
        }
        if let Some(&(m, _)) = IMM.iter().find(|x| x.1 == op) {
            return Some((2, format!("{m} {}", d8()?)));
        }
        if let Some(&(m, _)) = ADDR.iter().find(|x| x.1 == op) {
            return Some((3, format!("{m} {}", a16()?)));
        }
        if let Some(&(m, _)) = BRANCH.iter().find(|x| x.1 == op) {
            return Some((2, format!("{m} {}", target()?)));
        }
        Some(match op {
            0x12 => (1, "sr 1".into()),
            0x13 => (1, "sl 1".into()),
            0x14 => (1, "sr 4".into()),
            0x15 => (1, "sl 4".into()),
            0x30..=0x3f => (1, format!("ds {}", reg()?)),
            0x40..=0x4f => (1, format!("lr a,{}", reg()?)),
            0x50..=0x5f => (1, format!("lr {},a", reg()?)),
            0x60..=0x67 => (1, format!("lisu {}", op & 7)),
            0x68..=0x6f => (1, format!("lisl {}", op & 7)),
            0x71..=0x7f => (1, format!("lis {}", hex(u32::from(low), 1))),
            0x80..=0x87 => (2, format!("bt {},{}", op & 7, target()?)),
            0x90..=0x9f => (2, format!("bf {},{}", hex(u32::from(low), 1), target()?)),
            0xa0 | 0xa1 | 0xa4..=0xaf => (1, format!("ins {low}")),
            0xb0 | 0xb1 | 0xb4..=0xbf => (1, format!("outs {low}")),
            0xc0..=0xcf => (1, format!("as {}", reg()?)),
            0xd0..=0xdf => (1, format!("asd {}", reg()?)),
            0xe0..=0xef => (1, format!("xs {}", reg()?)),
            0xf0..=0xff => (1, format!("ns {}", reg()?)),
            _ => return None,
        })
    }
}
