use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::fs;
use std::path::Path;
use std::io::{Read, Write};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PacketTypes {
    Request = 0,
    Response = 1,
    File = 2,
    Image = 3,
    Text = 4,
    Binary = 5,
}

impl PacketTypes {
    pub fn from_u8(val: u8) -> Option<Self> {
        match val {
            0 => Some(PacketTypes::Request),
            1 => Some(PacketTypes::Response),
            2 => Some(PacketTypes::File),
            3 => Some(PacketTypes::Image),
            4 => Some(PacketTypes::Text),
            5 => Some(PacketTypes::Binary),
            _ => None,
        }
    }
}

#[derive(Debug)]
pub enum FragmentsOrPacket<'a> {
    Fragments(Vec<PacketFragment>),
    Packet(&'a Packet),
}

#[derive(Debug, Clone)]
pub struct Packet {
    pub packet_id: u64,
    pub packet_type: u8,
    pub packet_hash: String,
    pub data_len: u128,
    pub data: Vec<u8>,
    pub content_type: String,
    pub filename: Option<String>,
}

impl Packet {
    pub fn new(packet_type: PacketTypes, data: Vec<u8>, id: u64, content_type: String) -> Self {
        let mut packet = Self { 
            packet_id: id, 
            packet_type: packet_type as u8, 
            packet_hash: String::from(""), 
            data_len: data.len() as u128, 
            data,
            content_type,
            filename: None,
        };
        packet.packet_hash = packet.calculate_hash();
        packet
    }

    pub fn from_text(text: String, id: u64) -> Self {
        Self::new(PacketTypes::Text, text.as_bytes().to_vec(), id, "text/plain".to_string())
    }

    pub fn from_file(path: &str, id: u64) -> Result<Self, String> {
        let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
        let mut data = Vec::new();
        file.read_to_end(&mut data).map_err(|e| e.to_string())?;
        
        let content_type = Self::detect_mime_type(path);
        let filename = Path::new(path)
            .file_name()
            .and_then(|n| n.to_str())
            .map(|s| s.to_string());
        
        let mut packet = Self::new(
            Self::get_packet_type_for_mime(&content_type),
            data,
            id,
            content_type,
        );
        packet.filename = filename;
        
        Ok(packet)
    }

    fn get_packet_type_for_mime(mime: &str) -> PacketTypes {
        if mime.starts_with("image/") {
            PacketTypes::Image
        } else if mime.starts_with("text/") {
            PacketTypes::Text
        } else {
            PacketTypes::File
        }
    }

    fn detect_mime_type(path: &str) -> String {
        let extension = Path::new(path)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("");
        
        match extension.to_lowercase().as_str() {
            "txt" => "text/plain".to_string(),
            "html" | "htm" => "text/html".to_string(),
            "css" => "text/css".to_string(),
            "js" => "application/javascript".to_string(),
            "json" => "application/json".to_string(),
            "xml" => "application/xml".to_string(),
            "jpg" | "jpeg" => "image/jpeg".to_string(),
            "png" => "image/png".to_string(),
            "gif" => "image/gif".to_string(),
            "bmp" => "image/bmp".to_string(),
            "svg" => "image/svg+xml".to_string(),
            "webp" => "image/webp".to_string(),
            "pdf" => "application/pdf".to_string(),
            "zip" => "application/zip".to_string(),
            "tar" => "application/x-tar".to_string(),
            "gz" => "application/gzip".to_string(),
            "mp3" => "audio/mpeg".to_string(),
            "wav" => "audio/wav".to_string(),
            "mp4" => "video/mp4".to_string(),
            "avi" => "video/x-msvideo".to_string(),
            "mov" => "video/quicktime".to_string(),
            "doc" | "docx" => "application/msword".to_string(),
            "xls" | "xlsx" => "application/vnd.ms-excel".to_string(),
            "ppt" | "pptx" => "application/vnd.ms-powerpoint".to_string(),
            _ => "application/octet-stream".to_string(),
        }
    }

    fn calculate_hash(&self) -> String {
        let mut hasher = DefaultHasher::new();
        self.packet_id.hash(&mut hasher);
        self.packet_type.hash(&mut hasher);
        self.data.hash(&mut hasher);
        format!("{:x}", hasher.finish())
    }

    pub fn serialize(&self) -> Vec<u8> {
        let meta = format!(
            "{}\n{}\n{}\n{}\n{}\n",
            self.packet_type,
            self.packet_hash,
            self.data_len,
            self.content_type,
            self.filename.as_deref().unwrap_or("")
        );
        
        let mut result = meta.as_bytes().to_vec();
        result.extend_from_slice(&self.data);
        result
    }

    pub fn deserialize(bytes: &[u8]) -> Result<Self, String> {
        let mut meta_end = 0;
        let mut newline_count = 0;
        
        for (i, &byte) in bytes.iter().enumerate() {
            if byte == b'\n' {
                newline_count += 1;
                if newline_count == 5 {
                    meta_end = i;
                    break;
                }
            }
        }
        
        if newline_count != 5 {
            return Err("Invalid packet format: not enough metadata fields".to_string());
        }
        
        let meta = std::str::from_utf8(&bytes[..meta_end]).map_err(|e| e.to_string())?;
        let parts: Vec<&str> = meta.split('\n').collect();
        
        let packet_type = parts[0].parse::<u8>().map_err(|e| e.to_string())?;
        let packet_hash = parts[1].to_string();
        let data_len = parts[2].parse::<u128>().map_err(|e| e.to_string())?;
        let content_type = parts[3].to_string();
        let filename = if parts[4].is_empty() {
            None
        } else {
            Some(parts[4].to_string())
        };
        
        let data = bytes[meta_end + 1..].to_vec();
        let packet_id = 0;
        
        Ok(Self {
            packet_id,
            packet_type,
            packet_hash,
            data_len,
            data,
            content_type,
            filename,
        })
    }

    pub fn fragmentation(&self) -> FragmentsOrPacket {
        let ser = self.serialize();
        
        if ser.len() < u16::MAX as usize {
            return FragmentsOrPacket::Packet(self);
        }

        let mut packet_fragments = Vec::new();
        let chunk_size = u16::MAX as usize;
        let mut fragment_id = 0u64;
        
        for chunk in ser.chunks(chunk_size) {
            let fragment = PacketFragment {
                packet_id: self.packet_id,
                packet_fragment_id: fragment_id,
                data: chunk.to_vec(),
            };
            packet_fragments.push(fragment);
            fragment_id += 1;
        }

        FragmentsOrPacket::Fragments(packet_fragments)
    }

    pub fn get_meta(&self) -> PacketMeta {
        PacketMeta {
            packet_id: self.packet_id,
            packet_type: self.packet_type,
            packet_hash: self.packet_hash.clone(),
            data_len: self.data_len,
            content_type: self.content_type.clone(),
            filename: self.filename.clone(),
        }
    }

    pub fn save_to_file(&self, output_path: &str) -> Result<(), String> {
        let mut file = fs::File::create(output_path).map_err(|e| e.to_string())?;
        file.write_all(&self.data).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_data_as_string(&self) -> Result<String, String> {
        String::from_utf8(self.data.clone()).map_err(|e| e.to_string())
    }
}

#[derive(Debug, Clone)]
pub struct PacketMeta {
    pub packet_id: u64,
    pub packet_type: u8,
    pub packet_hash: String,
    pub data_len: u128,
    pub content_type: String,
    pub filename: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PacketFragment {
    pub packet_id: u64,
    pub packet_fragment_id: u64,
    pub data: Vec<u8>,
}

impl PacketFragment {
    pub fn serialize(&self) -> Vec<u8> {
        let header = format!(
            "{}\n{}\n",
            self.packet_id,
            self.packet_fragment_id
        );
        
        let mut result = header.as_bytes().to_vec();
        result.extend_from_slice(&self.data);
        result
    }

    pub fn deserialize(bytes: &[u8]) -> Result<Self, String> {
        let mut newline_count = 0;
        let mut header_end = 0;
        
        for (i, &byte) in bytes.iter().enumerate() {
            if byte == b'\n' {
                newline_count += 1;
                if newline_count == 2 {
                    header_end = i;
                    break;
                }
            }
        }
        
        if newline_count != 2 {
            return Err("Invalid fragment format".to_string());
        }
        
        let header = std::str::from_utf8(&bytes[..header_end]).map_err(|e| e.to_string())?;
        let parts: Vec<&str> = header.split('\n').collect();
        
        Ok(Self {
            packet_id: parts[0].parse::<u64>().map_err(|e| e.to_string())?,
            packet_fragment_id: parts[1].parse::<u64>().map_err(|e| e.to_string())?,
            data: bytes[header_end + 1..].to_vec(),
        })
    }
}

pub struct PacketAssembler {
    pub fragments: Vec<PacketFragment>,
    pub expected_count: Option<usize>,
}

impl PacketAssembler {
    pub fn new() -> Self {
        Self {
            fragments: Vec::new(),
            expected_count: None,
        }
    }

    pub fn add_fragment(&mut self, fragment: PacketFragment) {
        if self.expected_count.is_none() {
            self.expected_count = Some(fragment.packet_fragment_id as usize + 1);
        }
        self.fragments.push(fragment);
    }

    pub fn is_complete(&self) -> bool {
        if let Some(expected) = self.expected_count {
            self.fragments.len() == expected
        } else {
            false
        }
    }

    pub fn assemble(&self) -> Result<Vec<u8>, String> {
        if !self.is_complete() {
            return Err("Packet assembly incomplete".to_string());
        }

        let mut sorted = self.fragments.clone();
        sorted.sort_by_key(|f| f.packet_fragment_id);

        let mut result = Vec::new();
        for fragment in sorted {
            result.extend_from_slice(&fragment.data);
        }

        Ok(result)
    }
}