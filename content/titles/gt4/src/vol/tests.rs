use super::*;
use title_disc::disc::InMemory;

fn volume(pages: usize, at: &[(usize, [u8; 8])]) -> InMemory {
    let mut d = vec![0u8; pages * 0x800];
    for (page, start) in at {
        let h = page * 0x800;
        d[h..h + 8].copy_from_slice(start);
        d[h + 0x10..h + 0x14].copy_from_slice(&[0x00, 0x08, 5, 0]);
    }
    InMemory([("GT4.VOL".to_string(), d)].into_iter().collect())
}

/// The retail page first; else the first real header, never the decoy at the start.
#[test]
fn the_table_of_contents_is_found() {
    let toc = [0xAD, 0x90, 0xB9, 0xAC, 1, 0, 3, 0];
    let decoy = [0xAD, 0x90, 0xB9, 0xAC, 2, 0, 2, 0];
    let retail = TOC_PAGE as usize;
    let page = |at: &[(usize, [u8; 8])]| toc_page(&volume(0x2400, at), "GT4.VOL").ok();
    assert_eq!(page(&[(0, decoy), (0x10, toc), (retail, toc)]), Some(TOC_PAGE));
    assert_eq!(page(&[(0, decoy), (0x22B7, toc)]), Some(0x22B7));
    assert_eq!(page(&[(0, decoy), (0x400, toc)]), Some(0x400));
    assert_eq!(page(&[(0, decoy)]), None);
    assert!(toc_page(&volume(1, &[]), "GT4L1.VOL").is_err());
}
