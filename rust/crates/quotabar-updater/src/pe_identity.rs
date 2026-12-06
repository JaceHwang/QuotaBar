//! Safe ECMA-335 PE/CLI metadata parser for verifying managed `.NET` assembly identity.

use std::fs;
use std::path::Path;

use crate::error::{UpdaterError, UpdaterResult};

/// Parsed `.NET` assembly name and 3-part numeric version (`Major.Minor.Build`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagedAssemblyIdentity {
    /// Assembly simple name from the ECMA-335 `Assembly` table (`#Strings` heap).
    pub name: String,
    /// Major version.
    pub major: u16,
    /// Minor version.
    pub minor: u16,
    /// Build version.
    pub build: u16,
}

impl ManagedAssemblyIdentity {
    /// Formats the 3-component version string (`Major.Minor.Build`).
    #[must_use]
    pub fn numeric_version(&self) -> String {
        format!("{}.{}.{}", self.major, self.minor, self.build)
    }
}

/// Reads and verifies the ECMA-335 `Assembly` table identity from a managed PE file (`QuotaBar.dll`).
///
/// # Errors
/// Returns [`UpdaterError`] if the file is not a valid managed `.NET` assembly or lacks an
/// `Assembly` definition row.
pub fn read_managed_assembly_identity(path: &Path) -> UpdaterResult<ManagedAssemblyIdentity> {
    let data = fs::read(path)?;
    parse_managed_assembly_identity(&data)
}

/// Parses the ECMA-335 `Assembly` table identity from raw PE bytes.
///
/// # Errors
/// Returns [`UpdaterError`] if the PE or CLI metadata headers are invalid or missing.
pub fn parse_managed_assembly_identity(data: &[u8]) -> UpdaterResult<ManagedAssemblyIdentity> {
    if data.len() < 0x40 || &data[0..2] != b"MZ" {
        return Err(UpdaterError::io("Managed application identity is missing"));
    }
    let pe_offset = usize::try_from(read_u32(data, 0x3C)?)
        .map_err(|_| UpdaterError::io("Invalid PE header offset"))?;
    if data.get(pe_offset..pe_offset + 4) != Some(b"PE\0\0") {
        return Err(UpdaterError::io("Managed application identity is missing"));
    }

    let coff = pe_offset + 4;
    let section_count = usize::from(read_u16(data, coff + 2)?);
    let opt_size = usize::from(read_u16(data, coff + 16)?);
    let opt = coff + 20;
    let sections_offset = opt + opt_size;

    let magic = read_u16(data, opt)?;
    let (data_dirs_offset, dir_count_offset) = match magic {
        0x010B => (opt + 96, opt + 92),   // PE32
        0x020B => (opt + 112, opt + 108), // PE32+
        _ => return Err(UpdaterError::io("Managed application identity is missing")),
    };
    let dir_count = read_u32(data, dir_count_offset)?;
    if dir_count <= 14 {
        return Err(UpdaterError::io("Managed application identity is missing"));
    }
    let cli_dir_offset = data_dirs_offset + 14 * 8;
    let cli_rva = read_u32(data, cli_dir_offset)?;
    let cli_size = read_u32(data, cli_dir_offset + 4)?;
    if cli_rva == 0 || cli_size < 72 {
        return Err(UpdaterError::io("Managed application identity is missing"));
    }

    let sections = parse_sections(data, sections_offset, section_count)?;
    let cli_offset = rva_to_offset(&sections, cli_rva)?;
    let metadata_rva = read_u32(data, cli_offset + 8)?;
    let metadata_size = usize::try_from(read_u32(data, cli_offset + 12)?)
        .map_err(|_| UpdaterError::io("Invalid CLI metadata size"))?;
    if metadata_rva == 0 || metadata_size < 16 {
        return Err(UpdaterError::io("Managed application identity is missing"));
    }
    let meta_offset = rva_to_offset(&sections, metadata_rva)?;
    let meta = data
        .get(
            meta_offset
                ..meta_offset
                    .checked_add(metadata_size)
                    .ok_or_else(|| UpdaterError::io("Invalid CLI metadata range"))?,
        )
        .ok_or_else(|| UpdaterError::io("Managed application identity is missing"))?;

    parse_cli_metadata(meta)
}

#[derive(Debug, Clone, Copy)]
struct PeSection {
    virtual_address: u32,
    virtual_size: u32,
    raw_offset: u32,
    raw_size: u32,
}

fn parse_sections(data: &[u8], offset: usize, count: usize) -> UpdaterResult<Vec<PeSection>> {
    let mut sections = Vec::with_capacity(count);
    for idx in 0..count {
        let base = offset
            .checked_add(idx * 40)
            .ok_or_else(|| UpdaterError::io("Invalid PE section table"))?;
        sections.push(PeSection {
            virtual_size: read_u32(data, base + 8)?,
            virtual_address: read_u32(data, base + 12)?,
            raw_size: read_u32(data, base + 16)?,
            raw_offset: read_u32(data, base + 20)?,
        });
    }
    Ok(sections)
}

fn rva_to_offset(sections: &[PeSection], rva: u32) -> UpdaterResult<usize> {
    for s in sections {
        let span = s.virtual_size.max(s.raw_size);
        let end = s.virtual_address.saturating_add(span);
        if rva >= s.virtual_address && rva < end {
            let delta = rva - s.virtual_address;
            if delta < s.raw_size {
                let off = s
                    .raw_offset
                    .checked_add(delta)
                    .ok_or_else(|| UpdaterError::io("RVA overflow"))?;
                return usize::try_from(off).map_err(|_| UpdaterError::io("RVA out of range"));
            }
        }
    }
    Err(UpdaterError::io("Managed application identity is missing"))
}

fn parse_cli_metadata(meta: &[u8]) -> UpdaterResult<ManagedAssemblyIdentity> {
    if meta.get(0..4) != Some(b"BSJB") {
        return Err(UpdaterError::io("Managed application identity is missing"));
    }
    let ver_len = usize::try_from(read_u32(meta, 12)?)
        .map_err(|_| UpdaterError::io("Invalid CLI version length"))?;
    let padded_ver_len = (ver_len + 3) & !3;
    let streams_hdr = 16_usize
        .checked_add(padded_ver_len)
        .ok_or_else(|| UpdaterError::io("Invalid CLI metadata header"))?;
    let stream_count = usize::from(read_u16(meta, streams_hdr + 2)?);

    let mut pos = streams_hdr + 4;
    let mut tables_stream: Option<&[u8]> = None;
    let mut strings_stream: Option<&[u8]> = None;

    for _ in 0..stream_count {
        let offset = usize::try_from(read_u32(meta, pos)?)
            .map_err(|_| UpdaterError::io("Invalid stream offset"))?;
        let size = usize::try_from(read_u32(meta, pos + 4)?)
            .map_err(|_| UpdaterError::io("Invalid stream size"))?;
        pos += 8;
        let name_start = pos;
        let mut name_end = name_start;
        while name_end < meta.len() && meta[name_end] != 0 {
            name_end += 1;
        }
        if name_end >= meta.len() {
            return Err(UpdaterError::io("Unterminated CLI stream name"));
        }
        let name = std::str::from_utf8(&meta[name_start..name_end])
            .map_err(|_| UpdaterError::io("Invalid CLI stream name"))?;
        let name_total = (name_end - name_start) + 1;
        pos += (name_total + 3) & !3;

        let end = offset
            .checked_add(size)
            .ok_or_else(|| UpdaterError::io("CLI stream out of bounds"))?;
        let slice = meta
            .get(offset..end)
            .ok_or_else(|| UpdaterError::io("CLI stream out of bounds"))?;
        if name == "#~" || name == "#-" {
            tables_stream = Some(slice);
        } else if name == "#Strings" {
            strings_stream = Some(slice);
        }
    }

    let tables =
        tables_stream.ok_or_else(|| UpdaterError::io("Managed application identity is missing"))?;
    let strings = strings_stream
        .ok_or_else(|| UpdaterError::io("Managed application identity is missing"))?;
    parse_assembly_table(tables, strings)
}

fn parse_assembly_table(tables: &[u8], strings: &[u8]) -> UpdaterResult<ManagedAssemblyIdentity> {
    // Table 0x20 is the ECMA-335 Assembly table.
    const ASSEMBLY_TABLE: usize = 0x20;
    if tables.len() < 24 {
        return Err(UpdaterError::io("Managed application identity is invalid"));
    }
    let heap_sizes = tables[6];
    let valid = read_u64(tables, 8)?;

    if (valid & (1_u64 << ASSEMBLY_TABLE)) == 0 {
        return Err(UpdaterError::io("Managed application identity is invalid"));
    }

    let mut rows = [0_u32; 64];
    let mut pos = 24_usize;
    for (idx, slot) in rows.iter_mut().enumerate() {
        if (valid & (1_u64 << idx)) != 0 {
            *slot = read_u32(tables, pos)?;
            pos += 4;
        }
    }

    if rows[ASSEMBLY_TABLE] == 0 {
        return Err(UpdaterError::io("Managed application identity is invalid"));
    }

    let str_idx = if (heap_sizes & 0x01) != 0 {
        4_usize
    } else {
        2_usize
    };
    let guid_idx = if (heap_sizes & 0x02) != 0 {
        4_usize
    } else {
        2_usize
    };
    let blob_idx = if (heap_sizes & 0x04) != 0 {
        4_usize
    } else {
        2_usize
    };
    let sizes = TableSizes {
        rows,
        str_idx,
        guid_idx,
        blob_idx,
    };

    for (table_id, &row_count) in rows.iter().enumerate().take(ASSEMBLY_TABLE) {
        let count = usize::try_from(row_count)
            .map_err(|_| UpdaterError::io("Invalid metadata row count"))?;
        if count > 0 {
            let row_size = sizes.row_size(table_id)?;
            let skip = count
                .checked_mul(row_size)
                .ok_or_else(|| UpdaterError::io("Metadata table size overflow"))?;
            pos = pos
                .checked_add(skip)
                .ok_or_else(|| UpdaterError::io("Metadata table offset overflow"))?;
        }
    }

    // Assembly table row layout (ECMA-335 II.22.2):
    // HashAlgId(4), Major(2), Minor(2), Build(2), Revision(2), Flags(4), PublicKey(blob_idx), Name(str_idx), Culture(str_idx)
    let major = read_u16(tables, pos + 4)?;
    let minor = read_u16(tables, pos + 6)?;
    let build = read_u16(tables, pos + 8)?;
    let name_offset_pos = pos + 16 + blob_idx;
    let name_index = if str_idx == 4 {
        usize::try_from(read_u32(tables, name_offset_pos)?)
            .map_err(|_| UpdaterError::io("Invalid string index"))?
    } else {
        usize::from(read_u16(tables, name_offset_pos)?)
    };

    let name = read_c_string(strings, name_index)?;
    Ok(ManagedAssemblyIdentity {
        name,
        major,
        minor,
        build,
    })
}

struct TableSizes {
    rows: [u32; 64],
    str_idx: usize,
    guid_idx: usize,
    blob_idx: usize,
}

impl TableSizes {
    fn simple(&self, table: usize) -> usize {
        if self.rows[table] < 65_536 { 2 } else { 4 }
    }

    fn coded(&self, tag_bits: u32, tables: &[usize]) -> usize {
        let max_rows = tables
            .iter()
            .filter_map(|&t| self.rows.get(t).copied())
            .max()
            .unwrap_or(0);
        let limit = 1_u32 << (16 - tag_bits);
        if max_rows < limit { 2 } else { 4 }
    }

    #[allow(clippy::too_many_lines)]
    fn row_size(&self, table: usize) -> UpdaterResult<usize> {
        let s = self.str_idx;
        let g = self.guid_idx;
        let b = self.blob_idx;

        let type_def_or_ref = || self.coded(2, &[0x02, 0x01, 0x1B]);
        let has_constant = || self.coded(2, &[0x04, 0x08, 0x17]);
        let has_custom_attr = || {
            self.coded(
                5,
                &[
                    0x06, 0x04, 0x01, 0x02, 0x08, 0x09, 0x0A, 0x00, 0x0E, 0x17, 0x14, 0x11, 0x1A,
                    0x1B, 0x20, 0x23, 0x26, 0x27, 0x28, 0x2A, 0x2C, 0x2B,
                ],
            )
        };
        let has_field_marshal = || self.coded(1, &[0x04, 0x08]);
        let has_decl_security = || self.coded(2, &[0x02, 0x06, 0x20]);
        let member_ref_parent = || self.coded(3, &[0x02, 0x01, 0x1A, 0x06, 0x1B]);
        let has_semantics = || self.coded(1, &[0x14, 0x17]);
        let method_def_or_ref = || self.coded(1, &[0x06, 0x0A]);
        let member_forwarded = || self.coded(1, &[0x04, 0x06]);
        let custom_attr_type = || self.coded(3, &[0x06, 0x0A]);
        let resolution_scope = || self.coded(2, &[0x00, 0x1A, 0x23, 0x01]);

        let size = match table {
            0x00 => 2 + s + g + g + g,          // Module
            0x01 => resolution_scope() + s + s, // TypeRef
            0x02 => 4 + s + s + type_def_or_ref() + self.simple(0x04) + self.simple(0x06), // TypeDef
            0x03 => self.simple(0x04),                          // FieldPtr
            0x04 | 0x17 => 2 + s + b,                           // Field | Property
            0x05 => self.simple(0x06),                          // MethodPtr
            0x06 => 4 + 2 + 2 + s + b + self.simple(0x08),      // MethodDef
            0x07 => self.simple(0x08),                          // ParamPtr
            0x08 => 2 + 2 + s,                                  // Param
            0x09 => self.simple(0x02) + type_def_or_ref(),      // InterfaceImpl
            0x0A => member_ref_parent() + s + b,                // MemberRef
            0x0B => 2 + has_constant() + b,                     // Constant
            0x0C => has_custom_attr() + custom_attr_type() + b, // CustomAttribute
            0x0D => has_field_marshal() + b,                    // FieldMarshal
            0x0E => 2 + has_decl_security() + b,                // DeclSecurity
            0x0F => 2 + 4 + self.simple(0x02),                  // ClassLayout
            0x10 | 0x1D => 4 + self.simple(0x04),               // FieldLayout | FieldRVA
            0x11 | 0x1B => b,                                   // StandAloneSig | TypeSpec
            0x12 => self.simple(0x02) + self.simple(0x14),      // EventMap
            0x13 => self.simple(0x14),                          // EventPtr
            0x14 => 2 + s + type_def_or_ref(),                  // Event
            0x15 => self.simple(0x02) + self.simple(0x17),      // PropertyMap
            0x16 => self.simple(0x17),                          // PropertyPtr
            0x18 => 2 + self.simple(0x06) + has_semantics(),    // MethodSemantics
            0x19 => self.simple(0x02) + method_def_or_ref() + method_def_or_ref(), // MethodImpl
            0x1A => s,                                          // ModuleRef
            0x1C => 2 + member_forwarded() + s + self.simple(0x1A), // ImplMap
            0x1E | 0x1F => 4 + 4,                               // ENCLog | ENCMap
            _ => return Err(UpdaterError::io("Unsupported CLI metadata table")),
        };
        Ok(size)
    }
}

fn read_u16(data: &[u8], offset: usize) -> UpdaterResult<u16> {
    let slice = data
        .get(offset..offset + 2)
        .ok_or_else(|| UpdaterError::io("Unexpected EOF in PE metadata"))?;
    let bytes: [u8; 2] = slice
        .try_into()
        .map_err(|_| UpdaterError::io("Unexpected EOF in PE metadata"))?;
    Ok(u16::from_le_bytes(bytes))
}

fn read_u32(data: &[u8], offset: usize) -> UpdaterResult<u32> {
    let slice = data
        .get(offset..offset + 4)
        .ok_or_else(|| UpdaterError::io("Unexpected EOF in PE metadata"))?;
    let bytes: [u8; 4] = slice
        .try_into()
        .map_err(|_| UpdaterError::io("Unexpected EOF in PE metadata"))?;
    Ok(u32::from_le_bytes(bytes))
}

fn read_u64(data: &[u8], offset: usize) -> UpdaterResult<u64> {
    let slice = data
        .get(offset..offset + 8)
        .ok_or_else(|| UpdaterError::io("Unexpected EOF in PE metadata"))?;
    let bytes: [u8; 8] = slice
        .try_into()
        .map_err(|_| UpdaterError::io("Unexpected EOF in PE metadata"))?;
    Ok(u64::from_le_bytes(bytes))
}

fn read_c_string(heap: &[u8], offset: usize) -> UpdaterResult<String> {
    let tail = heap
        .get(offset..)
        .ok_or_else(|| UpdaterError::io("String index out of bounds"))?;
    let len = tail
        .iter()
        .position(|&b| b == 0)
        .ok_or_else(|| UpdaterError::io("Unterminated string in CLI metadata"))?;
    let text = std::str::from_utf8(&tail[..len])
        .map_err(|_| UpdaterError::io("Invalid UTF-8 in CLI metadata"))?;
    Ok(text.to_owned())
}
