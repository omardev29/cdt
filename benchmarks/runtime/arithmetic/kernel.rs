const MASK: u64 = 0xffff_ffff;

fn main() {
    #[cfg(runtime)]
    let (seed, iterations) = {
        fn read() -> u64 {
            let mut line = String::new();
            std::io::stdin().read_line(&mut line).unwrap();
            line.trim().parse().unwrap()
        }
        let seed = read();
        let iterations = read();
        assert!(seed <= MASK && iterations <= 1_000_000_000);
        (seed, iterations)
    };
    #[cfg(all(not(runtime), small))]
    let (seed, iterations) = (123_456_789, 384);
    #[cfg(all(not(runtime), not(small)))]
    let (seed, iterations) = (123_456_789, 100_000_000);
    println!("{}", checksum(seed, iterations));
}

fn checksum(seed: u64, iterations: u64) -> u64 {
    let mut x = seed;
    let mut y = seed ^ 0xa5a5_a5a5;
    let mut sum = 0_u64;
    let mut i = 0_u64;
    while i < iterations {
        x = x
            .checked_mul(1_664_525)
            .unwrap()
            .checked_add(1_013_904_223)
            .unwrap()
            & MASK;
        y = (y ^ x).checked_mul(69_069).unwrap().checked_add(1).unwrap() & MASK;
        sum = sum.checked_add(x ^ y).unwrap() & MASK;
        i = i.checked_add(1).unwrap();
    }
    sum
}
