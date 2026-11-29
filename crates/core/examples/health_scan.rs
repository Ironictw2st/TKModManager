//! Read-only: run the download-health checks over a Workshop content folder and print every
//! pack that fails, plus a count of the ones that pass.
//! `cargo run -p tkmm_core --example health_scan -- "<...>\workshop\content\779340"`
fn main() {
    let dir = std::env::args().nth(1).expect("workshop content folder");
    let mods = tkmm_core::packs::scan(None, Some(std::path::Path::new(&dir)), &[]);
    let mut ok = 0;
    for m in &mods {
        match tkmm_core::pack_health::verdict(m) {
            Some(v) => println!("{:?} {} {}: {}", v.severity, m.workshop_id.as_deref().unwrap_or(""), m.file, v.text),
            None => ok += 1,
        }
    }
    println!("{ok} of {} packs look whole", mods.len());
    if let Some(big) = mods.iter().max_by_key(|m| m.size) {
        pretend_short(std::path::Path::new(&big.path));
    }
}

/// Self-check on the biggest pack: pretend it is one byte short (nothing is written).
fn pretend_short(path: &std::path::Path) {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).unwrap();
    let len = f.metadata().unwrap().len();
    let mut head = vec![0u8; 36];
    f.read_exact(&mut head).unwrap();
    let r = tkmm_core::pack_health::check_with(len - 1, &head, |o, n| {
        let mut b = vec![0u8; n];
        f.seek(SeekFrom::Start(o)).ok()?;
        f.read_exact(&mut b).ok()?;
        Some(b)
    });
    println!("{} one byte short -> {r:?}", path.display());
}
