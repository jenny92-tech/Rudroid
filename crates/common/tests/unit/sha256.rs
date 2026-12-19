use super::*;

#[test]
fn sha256_matches_standard_vectors() {
    assert_eq!(
        hex(&digest(b"")),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        hex(&digest(b"abc")),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        hex(&digest(
            b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
        )),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
}

#[test]
fn streaming_update_matches_single_shot_digest() {
    let payload = b"rudroid-shader-cache-streaming-vector-0123456789abcdef-repeat-block";
    let mut hasher = Sha256::new();
    for chunk in payload.chunks(7) {
        hasher.update(chunk);
    }
    assert_eq!(hasher.finish(), digest(payload));
}
