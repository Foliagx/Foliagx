use std::collections::BTreeMap;
use std::sync::Arc;

use lopdf::encryption::crypt_filters::{Aes128CryptFilter, CryptFilter};
use lopdf::{Document, EncryptionState, EncryptionVersion, Permissions};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    assert!(
        args.len() >= 4,
        "usage: encrypt_fixture INPUT OUTPUT PASSWORD [2|4]"
    );
    let input = &args[1];
    let output = &args[2];
    let password = &args[3];
    let version: i64 = args
        .get(4)
        .and_then(|value| value.parse().ok())
        .unwrap_or(2);

    let mut document = Document::load(input).expect("input PDF should load");
    let permissions = Permissions::PRINTABLE
        | Permissions::COPYABLE
        | Permissions::COPYABLE_FOR_ACCESSIBILITY
        | Permissions::PRINTABLE_IN_HIGH_QUALITY;

    let requested = match version {
        2 => EncryptionVersion::V2 {
            document: &document,
            owner_password: password,
            user_password: password,
            key_length: 128,
            permissions,
        },
        4 => {
            let filter: Arc<dyn CryptFilter> = Arc::new(Aes128CryptFilter);
            EncryptionVersion::V4 {
                document: &document,
                encrypt_metadata: true,
                crypt_filters: BTreeMap::from([(b"StdCF".to_vec(), filter)]),
                stream_filter: b"StdCF".to_vec(),
                string_filter: b"StdCF".to_vec(),
                owner_password: password,
                user_password: password,
                permissions,
            }
        }
        other => panic!("unsupported encryption version {other}"),
    };

    let state = EncryptionState::try_from(requested).expect("encryption state should build");
    document.encrypt(&state).expect("document should encrypt");
    document
        .save(output)
        .expect("encrypted PDF should be written");
}
