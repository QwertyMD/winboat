use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

const SECTOR_SIZE: usize = 2048;

struct IsoEntry {
    name: String,
    is_dir: bool,
    children: Vec<usize>,
    data: Vec<u8>,
    extent_lba: u32,
    size_pvd: u32,
    size_svd: u32,
    pvd_lba: u32,
    svd_lba: u32,
    parent_idx: usize,
    dir_number: u16,
}

fn collect_tree(dir: &Path, parent_idx: usize, entries: &mut Vec<IsoEntry>) -> Result<(), String> {
    let mut items: Vec<_> = fs::read_dir(dir)
        .map_err(|e| format!("Failed reading {}: {e}", dir.display()))?
        .filter_map(|e| e.ok())
        .collect();
    items.sort_by_key(|e| e.file_name());

    for item in items {
        let path = item.path();
        let name = item.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let meta = item
            .metadata()
            .map_err(|e| format!("Failed metadata {}: {e}", path.display()))?;
        let idx = entries.len();
        if meta.is_dir() {
            entries.push(IsoEntry {
                name,
                is_dir: true,
                children: Vec::new(),
                data: Vec::new(),
                extent_lba: 0,
                size_pvd: 0,
                size_svd: 0,
                pvd_lba: 0,
                svd_lba: 0,
                parent_idx,
                dir_number: 0,
            });
            entries[parent_idx].children.push(idx);
            collect_tree(&path, idx, entries)?;
        } else if meta.is_file() {
            let data =
                fs::read(&path).map_err(|e| format!("Failed reading {}: {e}", path.display()))?;
            entries.push(IsoEntry {
                name,
                is_dir: false,
                children: Vec::new(),
                data,
                extent_lba: 0,
                size_pvd: 0,
                size_svd: 0,
                pvd_lba: 0,
                svd_lba: 0,
                parent_idx,
                dir_number: 0,
            });
            entries[parent_idx].children.push(idx);
        }
    }
    Ok(())
}

fn put_both_u16(buf: &mut [u8], offset: usize, val: u16) {
    buf[offset..offset + 2].copy_from_slice(&val.to_le_bytes());
    buf[offset + 2..offset + 4].copy_from_slice(&val.to_be_bytes());
}

fn put_both_u32(buf: &mut [u8], offset: usize, val: u32) {
    buf[offset..offset + 4].copy_from_slice(&val.to_le_bytes());
    buf[offset + 4..offset + 8].copy_from_slice(&val.to_be_bytes());
}

fn encode_pvd_name(name: &str, is_dir: bool) -> Vec<u8> {
    let clean: String = name
        .to_ascii_uppercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if is_dir {
        clean.into_bytes()
    } else {
        format!("{clean};1").into_bytes()
    }
}

fn encode_joliet_name(name: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(name.len() * 2);
    for unit in name.encode_utf16() {
        out.extend_from_slice(&unit.to_be_bytes());
    }
    out
}

fn build_dir_record(lba: u32, size: u32, is_dir: bool, ident: &[u8]) -> Vec<u8> {
    let mut rec_len = 33 + ident.len();
    if rec_len % 2 == 1 {
        rec_len += 1;
    }
    let mut rec = vec![0_u8; rec_len];
    rec[0] = rec_len as u8;
    put_both_u32(&mut rec, 2, lba);
    put_both_u32(&mut rec, 10, size);
    // Date: 2026-01-01 00:00:00 UTC
    rec[18] = 126;
    rec[19] = 1;
    rec[20] = 1;
    rec[25] = if is_dir { 0x02 } else { 0x00 };
    put_both_u16(&mut rec, 28, 1);
    rec[32] = ident.len() as u8;
    rec[33..33 + ident.len()].copy_from_slice(ident);
    rec
}

fn pack_dir_records(records: Vec<Vec<u8>>) -> Vec<u8> {
    let mut out = Vec::new();
    for rec in records {
        let rem = SECTOR_SIZE - (out.len() % SECTOR_SIZE);
        if rec.len() > rem && rem < SECTOR_SIZE {
            out.resize(out.len() + rem, 0);
        }
        out.extend_from_slice(&rec);
    }
    let rem = out.len() % SECTOR_SIZE;
    if rem != 0 {
        out.resize(out.len() + (SECTOR_SIZE - rem), 0);
    }
    if out.is_empty() {
        out.resize(SECTOR_SIZE, 0);
    }
    out
}

fn build_dir_bytes(entries: &[IsoEntry], dir_idx: usize, joliet: bool) -> Vec<u8> {
    let self_entry = &entries[dir_idx];
    let parent_entry = &entries[self_entry.parent_idx];
    let (self_lba, self_sz) = if joliet {
        (self_entry.svd_lba, self_entry.size_svd)
    } else {
        (self_entry.pvd_lba, self_entry.size_pvd)
    };
    let (par_lba, par_sz) = if joliet {
        (parent_entry.svd_lba, parent_entry.size_svd)
    } else {
        (parent_entry.pvd_lba, parent_entry.size_pvd)
    };

    let mut recs = vec![
        build_dir_record(self_lba, self_sz, true, &[0x00]),
        build_dir_record(par_lba, par_sz, true, &[0x01]),
    ];

    for &child_idx in &self_entry.children {
        let child = &entries[child_idx];
        let (lba, sz) = if child.is_dir {
            if joliet {
                (child.svd_lba, child.size_svd)
            } else {
                (child.pvd_lba, child.size_pvd)
            }
        } else {
            (child.extent_lba, child.data.len() as u32)
        };
        let ident = if joliet {
            encode_joliet_name(&child.name)
        } else {
            encode_pvd_name(&child.name, child.is_dir)
        };
        recs.push(build_dir_record(lba, sz, child.is_dir, &ident));
    }

    pack_dir_records(recs)
}

fn build_path_table(entries: &[IsoEntry], dir_indices: &[usize], joliet: bool, big_endian: bool) -> Vec<u8> {
    let mut out = Vec::new();
    for &idx in dir_indices {
        let e = &entries[idx];
        let ident = if idx == 0 {
            vec![0x00]
        } else if joliet {
            encode_joliet_name(&e.name)
        } else {
            encode_pvd_name(&e.name, true)
        };
        let lba = if joliet { e.svd_lba } else { e.pvd_lba };
        let parent_num = if idx == 0 {
            1
        } else {
            entries[e.parent_idx].dir_number
        };
        out.push(ident.len() as u8);
        out.push(0);
        if big_endian {
            out.extend_from_slice(&lba.to_be_bytes());
            out.extend_from_slice(&parent_num.to_be_bytes());
        } else {
            out.extend_from_slice(&lba.to_le_bytes());
            out.extend_from_slice(&parent_num.to_le_bytes());
        }
        out.extend_from_slice(&ident);
        if ident.len() % 2 == 1 {
            out.push(0);
        }
    }
    out
}

fn sectors_for(bytes: usize) -> u32 {
    bytes.div_ceil(SECTOR_SIZE).max(1) as u32
}

pub fn build_iso_from_dir(src_dir: &Path, out_iso: &Path, volume_id: &str) -> Result<(), String> {
    let mut entries = vec![IsoEntry {
        name: String::new(),
        is_dir: true,
        children: Vec::new(),
        data: Vec::new(),
        extent_lba: 0,
        size_pvd: 0,
        size_svd: 0,
        pvd_lba: 0,
        svd_lba: 0,
        parent_idx: 0,
        dir_number: 1,
    }];
    collect_tree(src_dir, 0, &mut entries)?;

    let mut dir_indices = Vec::new();
    let mut queue = std::collections::VecDeque::new();
    queue.push_back(0_usize);
    while let Some(idx) = queue.pop_front() {
        dir_indices.push(idx);
        for &child_idx in &entries[idx].children {
            if entries[child_idx].is_dir {
                queue.push_back(child_idx);
            }
        }
    }
    for (n, &idx) in dir_indices.iter().enumerate() {
        entries[idx].dir_number = (n + 1) as u16;
    }

    // Reserve sectors:
    // 0..15: System area
    // 16: PVD
    // 17: SVD (Joliet)
    // 18: Volume Descriptor Set Terminator
    // 19..: Path tables (4), then PVD dirs, then SVD dirs, then file extents
    // First compute dir sizes using dummy LBAs
    for &idx in &dir_indices {
        let pvd_bytes = build_dir_bytes(&entries, idx, false);
        let svd_bytes = build_dir_bytes(&entries, idx, true);
        entries[idx].size_pvd = pvd_bytes.len() as u32;
        entries[idx].size_svd = svd_bytes.len() as u32;
    }

    let pvd_pt_len = build_path_table(&entries, &dir_indices, false, false).len();
    let svd_pt_len = build_path_table(&entries, &dir_indices, true, false).len();

    let mut cursor = 19_u32;
    let pvd_l_pt_lba = cursor;
    cursor += sectors_for(pvd_pt_len);
    let pvd_m_pt_lba = cursor;
    cursor += sectors_for(pvd_pt_len);
    let svd_l_pt_lba = cursor;
    cursor += sectors_for(svd_pt_len);
    let svd_m_pt_lba = cursor;
    cursor += sectors_for(svd_pt_len);

    for &idx in &dir_indices {
        entries[idx].pvd_lba = cursor;
        cursor += sectors_for(entries[idx].size_pvd as usize);
    }
    for &idx in &dir_indices {
        entries[idx].svd_lba = cursor;
        cursor += sectors_for(entries[idx].size_svd as usize);
    }
    for e in &mut entries {
        if !e.is_dir {
            e.extent_lba = cursor;
            cursor += sectors_for(e.data.len());
        }
    }
    let total_sectors = cursor;

    let mut img = vec![0_u8; total_sectors as usize * SECTOR_SIZE];

    // Sector 16: Primary Volume Descriptor
    {
        let pvd = &mut img[16 * SECTOR_SIZE..17 * SECTOR_SIZE];
        pvd[0] = 1;
        pvd[1..6].copy_from_slice(b"CD001");
        pvd[6] = 1;
        pvd[8..40].fill(b' ');
        pvd[40..72].fill(b' ');
        let vol_ascii: Vec<u8> = volume_id
            .to_ascii_uppercase()
            .bytes()
            .take(32)
            .collect();
        pvd[40..40 + vol_ascii.len()].copy_from_slice(&vol_ascii);
        put_both_u32(pvd, 80, total_sectors);
        put_both_u16(pvd, 120, 1);
        put_both_u16(pvd, 124, 1);
        put_both_u16(pvd, 128, SECTOR_SIZE as u16);
        put_both_u32(pvd, 132, pvd_pt_len as u32);
        pvd[140..144].copy_from_slice(&pvd_l_pt_lba.to_le_bytes());
        pvd[148..152].copy_from_slice(&pvd_m_pt_lba.to_be_bytes());
        let root_rec = build_dir_record(entries[0].pvd_lba, entries[0].size_pvd, true, &[0x00]);
        pvd[156..156 + root_rec.len()].copy_from_slice(&root_rec);
        let iso_ts = b"2026010100000000\0";
        for off in [813, 830, 847, 864] {
            pvd[off..off + 17].copy_from_slice(iso_ts);
        }
        pvd[881] = 1;
    }

    // Sector 17: Supplementary Volume Descriptor (Joliet)
    {
        let svd = &mut img[17 * SECTOR_SIZE..18 * SECTOR_SIZE];
        svd[0] = 2;
        svd[1..6].copy_from_slice(b"CD001");
        svd[6] = 1;
        svd[8..40].fill(0);
        svd[40..72].fill(0);
        let jvol = encode_joliet_name(volume_id);
        let jlen = jvol.len().min(32);
        svd[40..40 + jlen].copy_from_slice(&jvol[..jlen]);
        put_both_u32(svd, 80, total_sectors);
        svd[88..91].copy_from_slice(b"%/@");
        put_both_u16(svd, 120, 1);
        put_both_u16(svd, 124, 1);
        put_both_u16(svd, 128, SECTOR_SIZE as u16);
        put_both_u32(svd, 132, svd_pt_len as u32);
        svd[140..144].copy_from_slice(&svd_l_pt_lba.to_le_bytes());
        svd[148..152].copy_from_slice(&svd_m_pt_lba.to_be_bytes());
        let root_rec = build_dir_record(entries[0].svd_lba, entries[0].size_svd, true, &[0x00]);
        svd[156..156 + root_rec.len()].copy_from_slice(&root_rec);
        let iso_ts = b"2026010100000000\0";
        for off in [813, 830, 847, 864] {
            svd[off..off + 17].copy_from_slice(iso_ts);
        }
        svd[881] = 1;
    }

    // Sector 18: Terminator
    {
        let term = &mut img[18 * SECTOR_SIZE..19 * SECTOR_SIZE];
        term[0] = 255;
        term[1..6].copy_from_slice(b"CD001");
        term[6] = 1;
    }

    let write_at = |img: &mut [u8], lba: u32, data: &[u8]| {
        let start = lba as usize * SECTOR_SIZE;
        img[start..start + data.len()].copy_from_slice(data);
    };

    write_at(&mut img, pvd_l_pt_lba, &build_path_table(&entries, &dir_indices, false, false));
    write_at(&mut img, pvd_m_pt_lba, &build_path_table(&entries, &dir_indices, false, true));
    write_at(&mut img, svd_l_pt_lba, &build_path_table(&entries, &dir_indices, true, false));
    write_at(&mut img, svd_m_pt_lba, &build_path_table(&entries, &dir_indices, true, true));

    for &idx in &dir_indices {
        write_at(&mut img, entries[idx].pvd_lba, &build_dir_bytes(&entries, idx, false));
        write_at(&mut img, entries[idx].svd_lba, &build_dir_bytes(&entries, idx, true));
    }
    for e in &entries {
        if !e.is_dir && !e.data.is_empty() {
            write_at(&mut img, e.extent_lba, &e.data);
        }
    }

    if let Some(parent) = out_iso.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed creating ISO dir: {e}"))?;
    }
    let mut f = File::create(out_iso).map_err(|e| format!("Failed creating ISO: {e}"))?;
    f.write_all(&img)
        .map_err(|e| format!("Failed writing ISO: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn iso_builder_writes_valid_pvd_and_joliet_headers() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let src = std::env::temp_dir().join(format!("winboat-iso-src-{nonce}"));
        let iso = std::env::temp_dir().join(format!("winboat-iso-{nonce}.iso"));
        fs::create_dir_all(src.join("oem")).unwrap();
        fs::write(src.join("autounattend.xml"), b"<unattend/>").unwrap();
        fs::write(src.join("oem/install.bat"), b"@echo off\n").unwrap();

        build_iso_from_dir(&src, &iso, "WINBOAT_OEM").unwrap();
        let bytes = fs::read(&iso).unwrap();
        assert_eq!(&bytes[16 * SECTOR_SIZE..16 * SECTOR_SIZE + 6], b"\x01CD001");
        assert_eq!(&bytes[17 * SECTOR_SIZE..17 * SECTOR_SIZE + 6], b"\x02CD001");
        assert_eq!(&bytes[18 * SECTOR_SIZE..18 * SECTOR_SIZE + 6], b"\xffCD001");
        assert!(bytes.windows(11).any(|w| w == b"<unattend/>"));

        let _ = fs::remove_dir_all(&src);
        let _ = fs::remove_file(&iso);
    }

    #[test]
    fn path_table_uses_breadth_first_non_decreasing_parents() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let src = std::env::temp_dir().join(format!("winboat-iso-bfs-{nonce}"));
        let iso = std::env::temp_dir().join(format!("winboat-iso-bfs-{nonce}.iso"));
        fs::create_dir_all(src.join("oem/server/scripts")).unwrap();
        fs::create_dir_all(src.join("oem/updater")).unwrap();
        fs::write(src.join("oem/server/scripts/apps.ps1"), b"echo ok\n").unwrap();
        fs::write(src.join("oem/updater/updater.exe"), b"MZ").unwrap();

        build_iso_from_dir(&src, &iso, "WINBOAT_OEM").unwrap();
        let bytes = fs::read(&iso).unwrap();
        let pvd = &bytes[16 * SECTOR_SIZE..17 * SECTOR_SIZE];
        let pt_len = u32::from_le_bytes(pvd[132..136].try_into().unwrap()) as usize;
        let pt_lba = u32::from_le_bytes(pvd[140..144].try_into().unwrap()) as usize;
        let pt = &bytes[pt_lba * SECTOR_SIZE..pt_lba * SECTOR_SIZE + pt_len];

        let mut offset = 0_usize;
        let mut parents = Vec::new();
        while offset < pt_len {
            let ident_len = pt[offset] as usize;
            let parent_num = u16::from_le_bytes(pt[offset + 6..offset + 8].try_into().unwrap());
            parents.push(parent_num);
            offset += 8 + ident_len + (ident_len % 2);
        }
        assert!(parents.len() >= 5);
        for w in parents.windows(2) {
            assert!(w[0] <= w[1], "Path table parent numbers not non-decreasing: {parents:?}");
        }

        let _ = fs::remove_dir_all(&src);
        let _ = fs::remove_file(&iso);
    }
}
