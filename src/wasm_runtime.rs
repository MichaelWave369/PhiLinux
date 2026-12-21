const WASI: &[u8] = &[
    0, 97, 115, 109, 1, 0, 0, 0, 1, 13, 2, 96, 4, 127, 127, 127, 127, 1, 127, 96, 0, 1, 127, 2, 35,
    1, 22, 119, 97, 115, 105, 95, 115, 110, 97, 112, 115, 104, 111, 116, 95, 112, 114, 101, 118,
    105, 101, 119, 49, 8, 102, 100, 95, 119, 114, 105, 116, 101, 0, 0, 3, 2, 1, 1, 5, 4, 1, 1, 1,
    1, 7, 16, 2, 6, 109, 101, 109, 111, 114, 121, 2, 0, 3, 114, 117, 110, 0, 1, 10, 14, 1, 12, 0,
    65, 1, 65, 0, 65, 1, 65, 8, 16, 0, 11, 11, 22, 1, 0, 65, 0, 11, 16, 12, 0, 0, 0, 4, 0, 0, 0, 0,
    0, 0, 0, 112, 104, 105, 10,
];
#[cfg(test)]
const LOOP: &[u8] = &[
    0, 97, 115, 109, 1, 0, 0, 0, 1, 5, 1, 96, 0, 1, 127, 3, 2, 1, 0, 7, 7, 1, 3, 114, 117, 110, 0,
    0, 10, 11, 1, 9, 0, 3, 64, 12, 0, 11, 65, 0, 11,
];
#[cfg(test)]
const TRAP: &[u8] = &[
    0, 97, 115, 109, 1, 0, 0, 0, 1, 5, 1, 96, 0, 1, 127, 3, 2, 1, 0, 7, 7, 1, 3, 114, 117, 110, 0,
    0, 10, 5, 1, 3, 0, 0, 11,
];
#[cfg(test)]
const MEM: &[u8] = &[
    0, 97, 115, 109, 1, 0, 0, 0, 1, 5, 1, 96, 0, 1, 127, 3, 2, 1, 0, 5, 3, 1, 0, 2, 7, 7, 1, 3,
    114, 117, 110, 0, 0, 10, 6, 1, 4, 0, 65, 0, 11,
];
#[cfg(test)]
const DENY_FS: &[u8] = &[
    0, 97, 115, 109, 1, 0, 0, 0, 1, 13, 2, 96, 4, 127, 127, 127, 127, 1, 127, 96, 0, 1, 127, 2, 36,
    1, 22, 119, 97, 115, 105, 95, 115, 110, 97, 112, 115, 104, 111, 116, 95, 112, 114, 101, 118,
    105, 101, 119, 49, 9, 112, 97, 116, 104, 95, 111, 112, 101, 110, 0, 0, 3, 2, 1, 1, 5, 4, 1, 1,
    1, 1, 7, 16, 2, 6, 109, 101, 109, 111, 114, 121, 2, 0, 3, 114, 117, 110, 0, 1, 10, 14, 1, 12,
    0, 65, 1, 65, 0, 65, 1, 65, 8, 16, 0, 11, 11, 22, 1, 0, 65, 0, 11, 16, 12, 0, 0, 0, 4, 0, 0, 0,
    0, 0, 0, 0, 112, 104, 105, 10,
];
#[cfg(test)]
const DENY_NET: &[u8] = &[
    0, 97, 115, 109, 1, 0, 0, 0, 1, 13, 2, 96, 4, 127, 127, 127, 127, 1, 127, 96, 0, 1, 127, 2, 36,
    1, 22, 119, 97, 115, 105, 95, 115, 110, 97, 112, 115, 104, 111, 116, 95, 112, 114, 101, 118,
    105, 101, 119, 49, 9, 115, 111, 99, 107, 95, 111, 112, 101, 110, 0, 0, 3, 2, 1, 1, 5, 4, 1, 1,
    1, 1, 7, 16, 2, 6, 109, 101, 109, 111, 114, 121, 2, 0, 3, 114, 117, 110, 0, 1, 10, 14, 1, 12,
    0, 65, 1, 65, 0, 65, 1, 65, 8, 16, 0, 11, 11, 22, 1, 0, 65, 0, 11, 16, 12, 0, 0, 0, 4, 0, 0, 0,
    0, 0, 0, 0, 112, 104, 105, 10,
];

use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    sync::{mpsc, Mutex},
    thread,
    time::Duration,
};
use wasmtime::{
    Caller, Config, Engine, Extern, ExternType, Linker, Module, Store, StoreLimits,
    StoreLimitsBuilder, Trap,
};

pub const RUNTIME_VERSION: &str = "wasmtime@36.0.25";
const WASI_HASH: &str = "e99119ac52920fef459a2694dd618731031b71996dee32208c718e0a658f9eac";
const OUTPUT_CAP: usize = 64;
const FUEL_CAP: u64 = 5_000;
const GUEST_WALL_MS: u64 = 500;
static QUALIFICATION_SLOT: Mutex<()> = Mutex::new(());

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct FixedResult {
    pub classification: &'static str,
    pub runtime_package: &'static str,
    pub runtime_binary_sha256: Option<String>,
    pub fixture_sha256: &'static str,
    pub output_text: String,
    pub guest_return: i32,
    pub host_imports: &'static [&'static str],
    pub memory_bytes_max: u32,
    pub fuel_max: u64,
    pub guest_epoch_deadline_ms: u64,
    pub compile_wall_deadline_qualified: bool,
    pub full_wasi_supported: bool,
    pub external_admission: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Complete(i32, Vec<u8>),
    RejectedImport,
    Fuel,
    Deadline,
    Trap,
    InstantiateRefused,
}

struct State {
    limits: StoreLimits,
    output: Vec<u8>,
}

// Exactly one preview1 ABI signature; everything else is intentionally unlinked.
// No host FD is touched. fd=1 is a logical index into the owned capture buffer.
fn fixture_fd_write(
    mut caller: Caller<'_, State>,
    fd: i32,
    iov: i32,
    count: i32,
    written: i32,
) -> i32 {
    const BADF: i32 = 8;
    const FAULT: i32 = 21;
    const INVAL: i32 = 28;
    const NOSPC: i32 = 51;

    if fd != 1 {
        return BADF;
    }
    if count != 1 {
        return INVAL;
    }
    let (Ok(iov), Ok(written)) = (usize::try_from(iov), usize::try_from(written)) else {
        return FAULT;
    };
    let Some(Extern::Memory(memory)) = caller.get_export("memory") else {
        return FAULT;
    };
    let mut descriptor = [0u8; 8];
    if memory.read(&caller, iov, &mut descriptor).is_err() {
        return FAULT;
    }
    let ptr = u32::from_le_bytes(descriptor[0..4].try_into().expect("fixed four bytes")) as usize;
    let len = u32::from_le_bytes(descriptor[4..8].try_into().expect("fixed four bytes")) as usize;
    if len > OUTPUT_CAP - caller.data().output.len() {
        return NOSPC;
    }
    let mut captured = [0u8; OUTPUT_CAP];
    if memory.read(&caller, ptr, &mut captured[..len]).is_err()
        || memory
            .write(&mut caller, written, &(len as u32).to_le_bytes())
            .is_err()
    {
        return FAULT;
    }
    caller.data_mut().output.extend_from_slice(&captured[..len]);
    0
}

/// Not public: only caller-independent byte constants are ever passed in.
/// Guest deadline and fuel do not bound Wasmtime's own compilation or host code.
fn run_fixture(bytes: &'static [u8], permit_fd_write: bool, fuel: u64) -> Result<Outcome, String> {
    let mut config = Config::new();
    config.consume_fuel(true).epoch_interruption(true);
    let engine = Engine::new(&config).map_err(|_| "engine_unavailable".to_string())?;
    let module = Module::new(&engine, bytes).map_err(|_| "invalid_fixture_module".to_string())?;
    let imports = module.imports().collect::<Vec<_>>();
    if permit_fd_write {
        if imports.len() != 1
            || imports[0].module() != "wasi_snapshot_preview1"
            || imports[0].name() != "fd_write"
            || !matches!(imports[0].ty(), ExternType::Func(_))
        {
            return Ok(Outcome::RejectedImport);
        }
    } else if !imports.is_empty() {
        return Ok(Outcome::RejectedImport);
    }
    let mut linker = Linker::<State>::new(&engine);
    if permit_fd_write {
        linker
            .func_wrap("wasi_snapshot_preview1", "fd_write", fixture_fd_write)
            .map_err(|_| "linker_configuration_failure".to_string())?;
    }
    let limits = StoreLimitsBuilder::new()
        .memory_size(65_536)
        .table_elements(0)
        .instances(1)
        .tables(0)
        .memories(1)
        .trap_on_grow_failure(true)
        .build();
    let mut store = Store::new(
        &engine,
        State {
            limits,
            output: Vec::new(),
        },
    );
    store.limiter(|s| &mut s.limits);
    store
        .set_fuel(fuel)
        .map_err(|_| "fuel_configuration_failure".to_string())?;
    store.set_epoch_deadline(1);

    let (tx, rx) = mpsc::channel();
    let timer_engine = engine.clone();
    let watchdog = thread::Builder::new()
        .name("fixture-epoch-watchdog".into())
        .spawn(move || {
            if matches!(
                rx.recv_timeout(Duration::from_millis(GUEST_WALL_MS)),
                Err(mpsc::RecvTimeoutError::Timeout)
            ) {
                timer_engine.increment_epoch();
            }
        })
        .map_err(|_| "watchdog_unavailable".to_string())?;
    // No fixed fixture has a start section. Compilation precedes the guest timer.
    let outcome = match linker.instantiate(&mut store, &module) {
        Err(_) => Ok(Outcome::InstantiateRefused),
        Ok(instance) => match instance.get_typed_func::<(), i32>(&mut store, "run") {
            Err(_) => Err("unexpected_fixture_export".to_string()),
            Ok(f) => match f.call(&mut store, ()) {
                Ok(value) => Ok(Outcome::Complete(
                    value,
                    std::mem::take(&mut store.data_mut().output),
                )),
                Err(e) => match e.downcast_ref::<Trap>() {
                    Some(Trap::OutOfFuel) => Ok(Outcome::Fuel),
                    Some(Trap::Interrupt) => Ok(Outcome::Deadline),
                    _ => Ok(Outcome::Trap),
                },
            },
        },
    };
    let _ = tx.send(());
    watchdog
        .join()
        .map_err(|_| "watchdog_cleanup_failed".to_string())?;
    outcome
}

/// Fixed WASI Preview 1 subset only. Accepts no guest, options, identity or environment input.
pub fn qualify_builtin() -> Result<FixedResult, String> {
    let _slot = QUALIFICATION_SLOT
        .try_lock()
        .map_err(|_| "qualification_slot_unavailable".to_string())?;
    if format!("{:x}", Sha256::digest(WASI)) != WASI_HASH {
        return Err("fixture_digest_mismatch".to_string());
    }
    let Outcome::Complete(value, bytes) = run_fixture(WASI, true, FUEL_CAP)? else {
        return Err("fixed_fixture_failed_to_complete".to_string());
    };
    if value != 0 || bytes != b"phi\n" {
        return Err("fixture_output_mismatch".to_string());
    }
    Ok(FixedResult {
        classification: "fixed_local_wasi_preview1_fd_write_fixture",
        runtime_package: RUNTIME_VERSION,
        runtime_binary_sha256: None,
        fixture_sha256: WASI_HASH,
        output_text: String::from_utf8(bytes).map_err(|_| "output_utf8")?,
        guest_return: value,
        host_imports: &["wasi_snapshot_preview1.fd_write"],
        memory_bytes_max: 65_536,
        fuel_max: FUEL_CAP,
        guest_epoch_deadline_ms: GUEST_WALL_MS,
        compile_wall_deadline_qualified: false,
        full_wasi_supported: false,
        external_admission: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_wasi_p1_stdout_and_core_return() {
        let result = qualify_builtin().unwrap();
        assert_eq!(result.guest_return, 0);
        assert_eq!(result.output_text, "phi\n");
        assert!(!result.external_admission && !result.full_wasi_supported);
        assert_eq!(
            run_fixture(crate::wasm::FIXTURE_BYTES, false, FUEL_CAP).unwrap(),
            Outcome::Complete(42, vec![])
        );
    }

    #[test]
    fn epoch_interrupts_fixed_synthetic_loop() {
        assert_eq!(
            run_fixture(LOOP, false, u64::MAX).unwrap(),
            Outcome::Deadline
        );
    }

    #[test]
    fn runtime_refusal_receipts() {
        let all = [
            (LOOP, false, 500, Outcome::Fuel),
            (TRAP, false, FUEL_CAP, Outcome::Trap),
            (MEM, false, FUEL_CAP, Outcome::InstantiateRefused),
            (DENY_FS, true, FUEL_CAP, Outcome::RejectedImport),
            (DENY_NET, true, FUEL_CAP, Outcome::RejectedImport),
            (WASI, false, FUEL_CAP, Outcome::RejectedImport),
        ];
        for (bytes, link, fuel, answer) in all {
            assert_eq!(run_fixture(bytes, link, fuel).unwrap(), answer);
        }
        // Positive control proving that the memory witness otherwise instantiates.
        let engine = Engine::default();
        let module = Module::new(&engine, MEM).unwrap();
        let mut store = Store::new(&engine, ());
        let instance = wasmtime::Instance::new(&mut store, &module, &[]).unwrap();
        assert_eq!(
            instance
                .get_typed_func::<(), i32>(&mut store, "run")
                .unwrap()
                .call(&mut store, ())
                .unwrap(),
            0
        );
    }
}
