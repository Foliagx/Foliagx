use lopdf::{Dictionary, Document, Object, StringFormat};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Metadata {
    pub title: String,
    pub author: String,
    pub subject: String,
    pub keywords: String,
    pub creator: String,
    pub producer: String,
    pub creation: String,
    pub modified: String,
    pub version: String,
}

impl Metadata {
    pub fn editable_mut(&mut self) -> [&mut String; 4] {
        [
            &mut self.title,
            &mut self.author,
            &mut self.subject,
            &mut self.keywords,
        ]
    }
}

pub fn read(bytes: &[u8]) -> Metadata {
    let mut metadata = Metadata {
        version: version(bytes),
        ..Metadata::default()
    };
    let Ok(document) = Document::load_mem(bytes) else {
        return metadata;
    };
    let info = match document.trailer.get(b"Info") {
        Ok(Object::Reference(id)) => document.get_object(*id).ok(),
        Ok(object) => Some(object),
        Err(_) => None,
    };
    let Some(Object::Dictionary(dict)) = info else {
        return metadata;
    };
    metadata.title = decode(dict, b"Title");
    metadata.author = decode(dict, b"Author");
    metadata.subject = decode(dict, b"Subject");
    metadata.keywords = decode(dict, b"Keywords");
    metadata.creator = decode(dict, b"Creator");
    metadata.producer = decode(dict, b"Producer");
    metadata.creation = decode(dict, b"CreationDate");
    metadata.modified = decode(dict, b"ModDate");
    metadata
}

pub fn write(base: &[u8], metadata: &Metadata) -> Result<Vec<u8>, String> {
    let mut document =
        Document::load_mem(base).map_err(|err| format!("could not read PDF: {err}"))?;
    let info_id = match document.trailer.get(b"Info").cloned() {
        Ok(Object::Reference(id)) => Some(id),
        _ => None,
    };
    let existing = info_id
        .and_then(|id| document.get_object(id).ok().cloned())
        .and_then(|object| object.as_dict().ok().cloned())
        .unwrap_or_default();
    let mut info = existing;
    for (key, value) in [
        (b"Title".as_slice(), metadata.title.as_str()),
        (b"Author", metadata.author.as_str()),
        (b"Subject", metadata.subject.as_str()),
        (b"Keywords", metadata.keywords.as_str()),
    ] {
        if value.is_empty() {
            info.remove(key);
        } else {
            info.set(key, text_string(value));
        }
    }
    let info_id = match info_id {
        Some(id) if info.is_empty() => {
            document.trailer.remove(b"Info");
            let _ = document.delete_object(id);
            None
        }
        Some(id) => {
            if let Ok(object) = document.get_object_mut(id) {
                *object = Object::Dictionary(info);
            }
            Some(id)
        }
        None if !info.is_empty() => Some(document.add_object(Object::Dictionary(info))),
        None => None,
    };
    if let Some(id) = info_id {
        document.trailer.set("Info", Object::Reference(id));
    }
    let mut out = Vec::with_capacity(base.len() + 1024);
    document
        .save_to(&mut out)
        .map_err(|err| format!("could not write PDF: {err}"))?;
    Ok(out)
}

fn version(bytes: &[u8]) -> String {
    let header = bytes.iter().take(16).copied().collect::<Vec<_>>();
    let text = String::from_utf8_lossy(&header);
    let Some(rest) = text.strip_prefix("%PDF-") else {
        return String::new();
    };
    let version: String = rest
        .chars()
        .take_while(|ch| ch.is_ascii_digit() || *ch == '.')
        .collect();
    if version.is_empty() {
        String::new()
    } else {
        format!("PDF {version}")
    }
}

fn decode(dict: &Dictionary, key: &[u8]) -> String {
    let Ok(object) = dict.get(key) else {
        return String::new();
    };
    match object {
        Object::String(bytes, StringFormat::Literal | StringFormat::Hexadecimal) => {
            decode_string(bytes)
        }
        _ => String::new(),
    }
}

fn decode_string(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let units = bytes[2..]
            .chunks_exact(2)
            .map(|pair| u16::from_be_bytes([pair[0], pair[1]]));
        return String::from_utf16_lossy(&units.collect::<Vec<_>>());
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let units = bytes[2..]
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]));
        return String::from_utf16_lossy(&units.collect::<Vec<_>>());
    }
    bytes
        .iter()
        .map(|&byte| if byte < 32 { ' ' } else { byte as char })
        .collect()
}

fn text_string(text: &str) -> Object {
    let mut bytes = vec![0xFE, 0xFF];
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_be_bytes());
    }
    Object::String(bytes, StringFormat::Hexadecimal)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_pdf() -> Vec<u8> {
        let objects: Vec<Vec<u8>> = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] >>".to_vec(),
            b"<< /Title (Simple) /Producer (Writer) /CreationDate (D:20260101) >>".to_vec(),
        ];
        let mut pdf = b"%PDF-1.7\n".to_vec();
        let mut offsets = vec![0usize];
        for (index, object) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
            pdf.extend_from_slice(object);
            pdf.extend_from_slice(b"\nendobj\n");
        }
        let xref = pdf.len();
        pdf.extend_from_slice(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
        pdf.extend_from_slice(b"0000000000 65535 f \n");
        for offset in offsets.iter().skip(1) {
            pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        pdf.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R /Info 4 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                objects.len() + 1
            )
            .as_bytes(),
        );
        pdf
    }

    #[test]
    fn reads_info_and_header_version() {
        let metadata = read(&sample_pdf());
        assert_eq!(metadata.version, "PDF 1.7");
        assert_eq!(metadata.title, "Simple");
        assert_eq!(metadata.producer, "Writer");
        assert_eq!(metadata.creation, "D:20260101");
    }

    #[test]
    fn writes_non_ascii_values_and_preserves_other_info_keys() {
        let bytes = sample_pdf();
        let mut metadata = read(&bytes);
        metadata.title = "你好，世界".into();
        metadata.author = "Zhou".into();
        let saved = write(&bytes, &metadata).unwrap();
        let reloaded = read(&saved);
        assert_eq!(reloaded.title, "你好，世界");
        assert_eq!(reloaded.author, "Zhou");
        assert_eq!(reloaded.producer, "Writer");
        assert_eq!(reloaded.version, "PDF 1.7");
    }

    #[test]
    fn clearing_editable_values_preserves_other_info_keys() {
        let bytes = sample_pdf();
        let metadata = Metadata::default();
        let saved = write(&bytes, &metadata).unwrap();
        let reloaded = read(&saved);
        assert_eq!(reloaded.title, "");
        assert_eq!(reloaded.producer, "Writer");
    }
}
