use super::*;

    #[test]
    fn feishu_launch_requires_the_exact_signing_publisher() {
        assert!(expected_publisher("Feishu.exe", "Beijing Feishu Technology Co.,Ltd."));
        assert!(expected_publisher("Lark.exe", "LARK TECHNOLOGIES PTE. LTD."));
        assert!(!expected_publisher("Feishu.exe", "Beijing Feishu Technology Co.,Ltd. Test"));
        assert!(!expected_publisher("Feishu.exe", "Lark Technologies Pte. Ltd."));
        assert!(!expected_publisher("other.exe", "Beijing Feishu Technology Co.,Ltd."));

        let file = std::env::current_exe().unwrap();
        let wide_file = wide(file.as_os_str());
        let handle = OpenOptions::new().read(true).open(&file).unwrap();
        assert!(!unsafe { trusted_file(PCWSTR(wide_file.as_ptr()), HANDLE(handle.as_raw_handle()), |signer| expected_publisher("Feishu.exe", signer)) });
    }
