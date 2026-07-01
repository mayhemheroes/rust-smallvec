// Additive in-process libFuzzer harness for smallvec (upstream v2 API).
//
// smallvec IS a proper library crate, so this fuzz crate depends on it as a
// library (path dep on ../..). This harness reproduces the EXACT op-dispatch
// logic of the upstream cargo-fuzz target (fuzz/fuzz_targets/smallvec_ops.rs,
// originally driven by AFL/honggfuzz) so the same public SmallVec API surface
// is exercised — but driven by libfuzzer-sys instead of afl/honggfuzz.
//
// The upstream `do_test`/`do_test_all` functions are module-private in that file
// (so they can't be #[path]-imported and CALLED across a module boundary), so
// the driver is inlined here verbatim. It only calls smallvec's PUBLIC API;
// upstream source is UNTOUCHED and this crate is purely additive.
//
// v2 API notes: SmallVec is const-generic `SmallVec<T, const N: usize>` (not the
// v1 `SmallVec<[T; N]>`), `smallvec::from_elem` is a free fn, insert-range uses
// `splice`, and retain uses `retain_mut` — matching upstream v2's own fuzz target.
#![no_main]

use libfuzzer_sys::fuzz_target;
use smallvec::SmallVec;

// There's no point growing too much, so try not to grow over this size.
const CAP_GROWTH: usize = 256;

macro_rules! next_usize {
    ($b:ident) => {
        $b.next().unwrap_or(0) as usize
    };
}

macro_rules! next_u8 {
    ($b:ident) => {
        $b.next().unwrap_or(0)
    };
}

fn black_box_iter(i: impl Iterator<Item = u8>) {
    // print to work as a black_box
    print!("{}", i.fold(0u8, |acc, e| acc.wrapping_add(e)));
}

fn black_box_slice(s: &[u8]) {
    black_box_iter(s.iter().copied())
}

fn black_box_mut_slice(s: &mut [u8]) {
    s.iter_mut().map(|e| *e = e.wrapping_add(1)).count();
    black_box_iter((s as &[u8]).iter().copied())
}

fn do_test<const N: usize>(data: &[u8]) -> SmallVec<u8, N> {
    let mut v = SmallVec::<u8, N>::new();

    let mut bytes = data.iter().copied();

    while let Some(op) = bytes.next() {
        match op % 27 {
            0 => {
                v = SmallVec::new();
            }
            1 => {
                v = SmallVec::with_capacity(next_usize!(bytes));
            }
            2 => {
                v = SmallVec::from_vec(v.to_vec());
            }
            3 => {
                black_box_iter(v.drain(..));
            }
            4 => {
                if v.len() < CAP_GROWTH {
                    v.push(next_u8!(bytes))
                }
            }
            5 => {
                v.pop();
            }
            6 => v.grow(next_usize!(bytes) + v.len()),
            7 => {
                if v.len() < CAP_GROWTH {
                    v.reserve(next_usize!(bytes))
                }
            }
            8 => {
                if v.len() < CAP_GROWTH {
                    v.reserve_exact(next_usize!(bytes))
                }
            }
            9 => v.shrink_to_fit(),
            10 => v.truncate(next_usize!(bytes)),
            11 => black_box_slice(v.as_slice()),
            12 => black_box_mut_slice(v.as_mut_slice()),
            13 => {
                if !v.is_empty() {
                    v.swap_remove(next_usize!(bytes) % v.len());
                }
            }
            14 => {
                v.clear();
            }
            15 => {
                if !v.is_empty() {
                    v.remove(next_usize!(bytes) % v.len());
                }
            }
            16 => {
                let insert_pos = next_usize!(bytes) % (v.len() + 1);
                v.insert(insert_pos, next_u8!(bytes));
            }
            17 => {
                let insert_pos = next_usize!(bytes) % (v.len() + 1);
                let how_many = next_usize!(bytes);
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    v.splice(insert_pos..insert_pos, (0..how_many).map(|_| bytes.next().unwrap()));
                }));

                if result.is_err() {
                    assert!(bytes.next().is_none());
                }
            }
            18 => {
                v = SmallVec::from_vec(v.into_vec());
            }

            19 => {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    v.retain_mut(|e| {
                        let alt_e = bytes.next().unwrap();
                        let retain = *e >= alt_e;
                        *e = e.wrapping_add(alt_e);
                        retain
                    });
                }));

                if result.is_err() {
                    assert!(bytes.next().is_none());
                }
            }
            20 => {
                v.dedup();
            }

            21 => {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    v.dedup_by(|a, b| {
                        let substitute = bytes.next().unwrap();
                        let dedup = a == b;
                        *a = a.wrapping_add(substitute);
                        *b = b.wrapping_add(substitute);
                        dedup
                    });
                }));

                if result.is_err() {
                    assert!(bytes.next().is_none());
                }
            }
            22 => {
                v = SmallVec::from(data);
            }

            23 => {
                if v.len() < CAP_GROWTH {
                    v.extend_from_slice(data)
                }
            }

            24 => {
                let a = next_usize!(bytes) % (v.len() + 1);
                let b = next_usize!(bytes) % (v.len() + 1);
                let (start, end) = (a.min(b), a.max(b));
                v.extend_from_within(start..end);
            }

            25 => {
                if v.len() < CAP_GROWTH {
                    v.resize(next_usize!(bytes), next_u8!(bytes));
                }
            }
            26 => {
                v = smallvec::from_elem(next_u8!(bytes), next_usize!(bytes));
            }
            _ => panic!("booo"),
        }
    }
    v
}

fn do_test_all(data: &[u8]) {
    do_test::<0>(data);
    do_test::<1>(data);
    do_test::<2>(data);
    do_test::<7>(data);
    do_test::<8>(data);
}

fuzz_target!(|data: &[u8]| {
    // Remove the panic hook so the driver's own catch_unwind guards behave as
    // the upstream afl/honggfuzz main()s intended.
    std::panic::set_hook(Box::new(|_| {}));
    do_test_all(data);
});
