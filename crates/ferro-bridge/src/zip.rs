//! Writes the simplest kind of zip file, which VS Code needs for an extension.

/// The start of the year 1980, the first day that a zip file knows.
const FIRST_DAY: u16 = 0x21;

fn sum(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0, |sum, byte| {
        (0..8).fold(sum ^ u32::from(*byte), |sum, _| {
            if sum & 1 == 1 { (sum >> 1) ^ 0xedb8_8320 } else { sum >> 1 }
        })
    })
}

/// Packs small files without compression.
pub fn pack(files: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut packed, mut list) = (Vec::new(), Vec::new());
    for (name, content) in files {
        let start = packed.len() as u32;
        let size = (content.len() as u32).to_le_bytes();
        // Version, flag for names in UTF-8, no compression, time and day.
        let mut facts = Vec::new();
        for number in [20u16, 0x800, 0, 0, FIRST_DAY] {
            facts.extend(number.to_le_bytes());
        }
        facts.extend(sum(content).to_le_bytes());
        facts.extend([size, size].concat());
        facts.extend((name.len() as u16).to_le_bytes());
        facts.extend([0; 2]);
        packed.extend(b"PK\x03\x04");
        packed.extend(&facts);
        packed.extend(name.as_bytes());
        packed.extend(*content);
        list.extend(b"PK\x01\x02\x14\x00");
        list.extend(&facts);
        list.extend([0; 10]);
        list.extend(start.to_le_bytes());
        list.extend(name.as_bytes());
    }
    let count = (files.len() as u16).to_le_bytes();
    let (size, start) = ((list.len() as u32).to_le_bytes(), (packed.len() as u32).to_le_bytes());
    packed.extend(list);
    packed.extend(b"PK\x05\x06\0\0\0\0");
    packed.extend([count, count].concat());
    packed.extend([size, start].concat());
    packed.extend([0; 2]);
    packed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums() {
        assert_eq!(sum(b"123456789"), 0xcbf4_3926);
        assert_eq!(pack(&[]).len(), 22);
    }
}
