use ifa_bytecode::{
    embedded::{EMBEDDED_HEADER_LEN, EMBEDDED_MAGIC, EMBEDDED_VERSION},
    format::BytecodeHeader,
    validate_bytecode,
};
use ifa_embedded::{EmbeddedConfig, EmbeddedVm};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn fuzz_validate_bytecode_never_panics(data in proptest::collection::vec(any::<u8>(), 0..512)) {
        let _ = BytecodeHeader::from_bytes(&data);
        let _ = validate_bytecode(&data);
    }

    #[test]
    fn fuzz_embedded_load_image_never_panics(data in proptest::collection::vec(any::<u8>(), 0..512)) {
        let mut vm = EmbeddedVm::<256, 64>::new(EmbeddedConfig::standard());
        if let Ok(code) = vm.load_image(&data) {
            let _ = vm.start(code);
        }
    }

    #[test]
    fn fuzz_embedded_valid_header_load_image_never_panics(
        str_len in 0u16..64u16,
        code_len in 0u32..128u32,
        payload in proptest::collection::vec(any::<u8>(), 0..256),
    ) {
        let mut image = Vec::with_capacity(EMBEDDED_HEADER_LEN + payload.len());
        image.extend_from_slice(&EMBEDDED_MAGIC);
        image.extend_from_slice(&EMBEDDED_VERSION.to_le_bytes());
        image.extend_from_slice(&str_len.to_le_bytes());
        image.extend_from_slice(&code_len.to_le_bytes());
        image.extend_from_slice(&payload);

        let mut vm = EmbeddedVm::<256, 64>::new(EmbeddedConfig::standard());
        if let Ok(code) = vm.load_image(&image) {
            let _ = vm.start(code);
        }
    }
}
