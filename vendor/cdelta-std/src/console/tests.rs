use super::*;

#[test]
fn formats_values_with_optional_lf() {
    let mut output = Vec::new();
    write_to(&mut output, "value: ", false).unwrap();
    write_to(&mut output, 42, true).unwrap();
    write_to(&mut output, true, true).unwrap();
    assert_eq!(output, b"value: 42\ntrue\n");
}

#[test]
fn returns_write_failure_to_the_caller() {
    struct Closed;

    impl Write for Closed {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::Error::from(io::ErrorKind::BrokenPipe))
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    assert_eq!(
        write_to(&mut Closed, "hello", true).unwrap_err().kind(),
        io::ErrorKind::BrokenPipe
    );
}
