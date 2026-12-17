fn with_rng<T>(sample: impl FnOnce(&mut Rng) -> Result<T, RandomError>) -> Result<T, RandomError> {
    static STATE: crate::sync::OnceLock<RefCell<Rng>> = crate::sync::OnceLock::new();
    if STATE.get().is_none() {
        let mut buffer = [0; 8];
        let mut tail: &mut [u8] = &mut buffer;
        while !tail.is_empty() {
            match crate::platform::os::entropy(tail) {
                Ok(0) => return Err(RandomError::Entropy),
                Ok(count) => tail = &mut tail[count..],
                Err(4) => continue,
                Err(_) => return Err(RandomError::Entropy),
            }
        }
        let _ = STATE.set(RefCell::new(Rng::seeded(u64::from_ne_bytes(buffer))));
    }
    sample(&mut STATE.get().unwrap().borrow_mut())
}
