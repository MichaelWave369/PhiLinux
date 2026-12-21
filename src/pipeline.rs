//! R03 local virtual pipeline. Threaded transport has bounded channels; no child processes.
use std::collections::BTreeMap;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
#[cfg(not(target_arch = "wasm32"))]
use std::thread;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Duration;

use crate::shell::{self, Atom, Command, RedirectKind, Shell, ShellError, ShellResult, Word};
use crate::vfs::Vfs;

pub const UTILITIES: &[&str] = &[
    "awk", "cut", "grep", "head", "sed", "sort", "tail", "tee", "tr", "uniq", "wc",
];
const VIRTUAL_METHOD: &str = "SIMULATED";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PipelineLimits {
    pub bytes: usize,
    pub frame_bytes: usize,
    pub channel_frames: usize,
    pub pipefail: bool,
}
impl Default for PipelineLimits {
    fn default() -> Self {
        Self {
            bytes: 65536,
            frame_bytes: 512,
            channel_frames: 4,
            pipefail: false,
        }
    }
}
impl PipelineLimits {
    fn validate(self) -> Result<Self, ShellError> {
        if !((1..=65536).contains(&self.bytes)
            && (1..=4096).contains(&self.frame_bytes)
            && (1..=16).contains(&self.channel_frames))
        {
            return Err(shell::error("PIPELINE_LIMIT_CONFIG", 0));
        }
        Ok(self)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageReceipt {
    pub job: usize,
    pub stage: usize,
    pub command: String,
    pub status: i32,
    pub stdin_bytes: usize,
    pub stdout_bytes: usize,
    pub stderr_bytes: usize,
    pub pipe_bytes: usize,
    pub backpressure_waits: Option<usize>,
    pub transport: &'static str,
    pub classification: &'static str,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipelineResult {
    pub terminal: ShellResult,
    pub stages: Vec<StageReceipt>,
    pub pipefail: bool,
    pub classification: &'static str,
}

#[derive(Debug)]
struct Write {
    path: String,
    bytes: Vec<u8>,
    append: bool,
}
struct Plan {
    name: String,
    args: Vec<String>,
    env: BTreeMap<String, String>,
    fixed_input: Option<Vec<u8>>,
    stdout_path: Option<(String, bool)>,
    stderr_path: Option<String>,
    tee_path: Option<(String, bool)>,
}
struct Stage {
    receipt: StageReceipt,
    output: ShellResult,
    writes: Vec<Write>,
}

fn cancelled(cancel: &(impl Fn() -> bool + Sync)) -> Result<(), ShellError> {
    if cancel() {
        Err(shell::error("CANCELLED", 0))
    } else {
        Ok(())
    }
}

fn all_names() -> Vec<&'static str> {
    let mut names = shell::BUILTINS.to_vec();
    names.extend_from_slice(UTILITIES);
    names.sort_unstable();
    names
}

#[derive(Clone, Copy)]
enum Pattern {
    Literal(char),
    One,
    Many,
}
fn glob_pattern(
    word: &Word,
    env: &BTreeMap<String, String>,
    status: i32,
) -> Result<Vec<Pattern>, ShellError> {
    let mut result = Vec::new();
    for atom in &word.0 {
        match atom {
            Atom::Glob('*') => result.push(Pattern::Many),
            Atom::Glob('?') => result.push(Pattern::One),
            other => result.extend(
                shell::expand(&Word(vec![other.clone()]), env, status)?
                    .chars()
                    .map(Pattern::Literal),
            ),
        }
    }
    if result.len() > 256 {
        Err(shell::error("GLOB_PATTERN_LIMIT", 0))
    } else {
        Ok(result)
    }
}
fn matches(pattern: &[Pattern], name: &str) -> bool {
    let chars: Vec<_> = name.chars().collect();
    if chars.len() > 512 {
        return false;
    }
    let mut prev = vec![false; chars.len() + 1];
    prev[0] = true;
    for part in pattern {
        let mut next = vec![false; chars.len() + 1];
        if matches!(part, Pattern::Many) {
            next[0] = prev[0];
        }
        for i in 1..=chars.len() {
            next[i] = match part {
                Pattern::Many => prev[i] || (chars[i - 1] != '/' && next[i - 1]),
                Pattern::One => chars[i - 1] != '/' && prev[i - 1],
                Pattern::Literal(c) => *c == chars[i - 1] && prev[i - 1],
            };
        }
        prev = next;
    }
    prev[chars.len()]
}
fn expand_arguments(command: &Command, state: &Shell, fs: &Vfs) -> Result<Vec<String>, ShellError> {
    let mut argv = Vec::new();
    for word in &command.args {
        if !shell::has_glob(word) {
            argv.push(shell::expand(word, &state.environment, state.status)?);
        } else {
            let pattern = glob_pattern(word, &state.environment, state.status)?;
            let absolute = pattern
                .first()
                .is_some_and(|x| matches!(x, Pattern::Literal('/')));
            let prefix = fs.cwd().trim_end_matches('/').to_owned() + "/";
            let mut paths = fs.paths();
            paths.sort();
            paths.dedup();
            let begin = argv.len();
            for path in &paths {
                if let Some(candidate) = if absolute {
                    Some(path.as_str())
                } else {
                    path.strip_prefix(&prefix)
                } {
                    if matches(&pattern, candidate) {
                        argv.push(candidate.to_owned());
                    }
                    if argv.len() > 64 {
                        return Err(shell::error("ARGUMENT_LIMIT", 0));
                    }
                }
            }
            if argv.len() == begin {
                return Err(shell::error("GLOB_NO_MATCH", 0));
            }
        }
        if argv.len() > 64 {
            return Err(shell::error("ARGUMENT_LIMIT", 0));
        }
    }
    Ok(argv)
}

fn plan(command: &Command, state: &Shell, fs: &Vfs, limit: usize) -> Result<Plan, ShellError> {
    let mut p = Plan {
        name: command
            .name
            .clone()
            .ok_or(shell::error("PIPELINE_NAME", 0))?,
        args: expand_arguments(command, state, fs)?,
        env: state.assigned(&command.assignments)?,
        fixed_input: None,
        stdout_path: None,
        stderr_path: None,
        tee_path: None,
    };
    for redirect in &command.redirects {
        let path = shell::expand(&redirect.target, &state.environment, state.status)?;
        if path.is_empty() {
            return Err(shell::error("EMPTY_VIRTUAL_PATH", 0));
        }
        match redirect.kind {
            RedirectKind::Input => {
                let data = fs
                    .read_file(&path)
                    .map_err(|_| shell::error("VFS_READ_REFUSED", 0))?;
                if data.len() > limit {
                    return Err(shell::error("PIPE_INPUT_LIMIT", 0));
                }
                p.fixed_input = Some(data);
            }
            RedirectKind::Output | RedirectKind::Append => {
                p.stdout_path = Some((path, redirect.kind == RedirectKind::Append))
            }
            RedirectKind::Error => p.stderr_path = Some(path),
        }
    }
    if p.name == "tee" {
        match p.args.as_slice() {
            [path] if !path.starts_with('-') => p.tee_path = Some((path.clone(), false)),
            [flag, path] if flag == "-a" && !path.starts_with('-') => {
                p.tee_path = Some((path.clone(), true))
            }
            _ => {}
        }
    }
    Ok(p)
}

#[cfg(not(target_arch = "wasm32"))]
fn receive(
    rx: Receiver<Vec<u8>>,
    limit: usize,
    cancel: &(impl Fn() -> bool + Sync),
) -> Result<Vec<u8>, ShellError> {
    let mut data = Vec::new();
    loop {
        cancelled(cancel)?;
        match rx.recv_timeout(Duration::from_millis(2)) {
            Ok(frame) => shell::append(&mut data, &frame, limit)
                .map_err(|_| shell::error("PIPE_INPUT_LIMIT", 0))?,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
        }
    }
    Ok(data)
}
#[cfg(not(target_arch = "wasm32"))]
fn send(
    tx: SyncSender<Vec<u8>>,
    bytes: &[u8],
    limits: PipelineLimits,
    cancel: &(impl Fn() -> bool + Sync),
) -> Result<(usize, usize), ShellError> {
    let mut transferred = 0;
    let mut waits: usize = 0;
    for chunk in bytes.chunks(limits.frame_bytes) {
        let mut frame = chunk.to_vec();
        loop {
            cancelled(cancel)?;
            match tx.try_send(frame) {
                Ok(()) => {
                    transferred += chunk.len();
                    break;
                }
                Err(TrySendError::Full(f)) => {
                    frame = f;
                    waits = waits.saturating_add(1);
                    thread::yield_now();
                }
                Err(TrySendError::Disconnected(_)) => {
                    return Err(shell::error("PIPE_RECEIVER_CLOSED", 0))
                }
            }
        }
    }
    Ok((transferred, waits))
}

fn success(bytes: Vec<u8>) -> ShellResult {
    ShellResult {
        stdout: bytes,
        ..ShellResult::default()
    }
}
fn usage() -> ShellResult {
    shell::failure(2, "unsupported virtual utility arguments")
}
fn line_count(args: &[String]) -> Option<usize> {
    match args {
        [] => Some(10),
        [flag, n] if flag == "-n" => n.parse::<usize>().ok().filter(|v| *v <= 1024),
        _ => None,
    }
}
fn lines(input: &[u8]) -> Vec<&[u8]> {
    input.split_inclusive(|b| *b == b'\n').collect()
}
fn strip_lf(line: &[u8]) -> &[u8] {
    line.strip_suffix(b"\n").unwrap_or(line)
}
fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    needle.is_empty() || haystack.windows(needle.len()).any(|w| w == needle)
}
fn bound_append(out: &mut Vec<u8>, b: &[u8], cap: usize) -> Result<(), ShellError> {
    shell::append(out, b, cap)
}

fn utility(
    name: &str,
    args: &[String],
    input: &[u8],
    cap: usize,
    cancel: &(impl Fn() -> bool + Sync),
) -> Result<ShellResult, ShellError> {
    cancelled(cancel)?;
    match name {
        "tee" => return Ok(success(input.to_vec())),
        "wc" => {
            let n = input.iter().filter(|x| **x == b'\n').count();
            let b = input.len();
            let selected = match args {
                [flag] if flag == "-c" => format!("{b}\n"),
                [flag] if flag == "-l" => format!("{n}\n"),
                [] | [_] => {
                    let s = match std::str::from_utf8(input) {
                        Ok(v) => v,
                        Err(_) => return Ok(shell::failure(2, "wc: word counting requires UTF-8")),
                    };
                    let w = s.split_whitespace().count();
                    match args {
                        [] => format!("{n} {w} {b}\n"),
                        [flag] if flag == "-w" => format!("{w}\n"),
                        _ => return Ok(usage()),
                    }
                }
                _ => return Ok(usage()),
            };
            return Ok(success(selected.into_bytes()));
        }
        "tr" => {
            let [from, to] = args else {
                return Ok(usage());
            };
            if from.is_empty()
                || from.len() != to.len()
                || from.len() > 128
                || !from.is_ascii()
                || !to.is_ascii()
                || from.contains('-')
                || to.contains('-')
                || from.contains('[')
                || to.contains('[')
            {
                return Ok(usage());
            }
            let mut map = [0u8; 256];
            for (i, n) in map.iter_mut().enumerate() {
                *n = i as u8;
            }
            let mut seen = [false; 256];
            for (a, b) in from.bytes().zip(to.bytes()) {
                if seen[a as usize] {
                    return Ok(usage());
                }
                seen[a as usize] = true;
                map[a as usize] = b;
            }
            return Ok(success(input.iter().map(|x| map[*x as usize]).collect()));
        }
        _ => {}
    }
    let mut rows = lines(input);
    let mut out = Vec::new();
    match name {
        "head" | "tail" => {
            let Some(n) = line_count(args) else {
                return Ok(usage());
            };
            if name == "head" {
                rows.truncate(n);
            } else {
                rows.drain(..rows.len().saturating_sub(n));
            }
            for row in rows {
                bound_append(&mut out, row, cap)?;
            }
        }
        "grep" => {
            let pattern = match args {
                [p] if !p.starts_with('-') => p,
                [flag, p] if flag == "-F" => p,
                _ => return Ok(usage()),
            };
            if pattern.len() > 128 {
                return Ok(usage());
            }
            let mut found = false;
            for row in rows {
                cancelled(cancel)?;
                if contains(strip_lf(row), pattern.as_bytes()) {
                    found = true;
                    bound_append(&mut out, strip_lf(row), cap)?;
                    bound_append(&mut out, b"\n", cap)?;
                }
            }
            if !found {
                return Ok(ShellResult {
                    status: 1,
                    ..ShellResult::default()
                });
            }
        }
        "sort" | "uniq" => {
            if !args.is_empty() {
                return Ok(usage());
            }
            if name == "sort" {
                rows.sort_by(|a, b| strip_lf(a).cmp(strip_lf(b)));
            } else {
                rows.dedup_by(|a, b| strip_lf(a) == strip_lf(b));
            }
            for row in rows {
                cancelled(cancel)?;
                bound_append(&mut out, strip_lf(row), cap)?;
                bound_append(&mut out, b"\n", cap)?;
            }
        }
        "cut" => {
            let [d, delimiter, f, field] = args else {
                return Ok(usage());
            };
            if d != "-d" || f != "-f" || delimiter.len() != 1 || !delimiter.is_ascii() {
                return Ok(usage());
            }
            let Some(n) = field
                .parse::<usize>()
                .ok()
                .filter(|v| (1..=128).contains(v))
            else {
                return Ok(usage());
            };
            let delim = delimiter.as_bytes()[0];
            for row in rows {
                cancelled(cancel)?;
                let row = strip_lf(row);
                let selected = if !row.contains(&delim) {
                    row
                } else {
                    row.split(|b| *b == delim).nth(n - 1).unwrap_or(b"")
                };
                bound_append(&mut out, selected, cap)?;
                bound_append(&mut out, b"\n", cap)?;
            }
        }
        "sed" => {
            let [script] = args else {
                return Ok(usage());
            };
            let fields: Vec<_> = script.split('/').collect();
            let ["s", from, to, flag] = fields.as_slice() else {
                return Ok(usage());
            };
            // Other characters are refused instead of accidentally implying BRE behavior.
            let literal = |value: &str| {
                value.len() <= 128
                    && value
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_'))
            };
            if from.is_empty() || !literal(from) || !literal(to) || !matches!(*flag, "" | "g") {
                return Ok(usage());
            }
            for row in rows {
                cancelled(cancel)?;
                let line = match std::str::from_utf8(strip_lf(row)) {
                    Ok(v) => v,
                    Err(_) => return Ok(shell::failure(2, "sed: UTF-8 required")),
                };
                let count = if *flag == "g" {
                    line.matches(from).count()
                } else {
                    usize::from(line.contains(from))
                };
                let emitted = line.len() - count * from.len() + count * to.len();
                if emitted + 1 > cap.saturating_sub(out.len()) {
                    return Err(shell::error("OUTPUT_LIMIT", 0));
                }
                let value = if *flag == "g" {
                    line.replace(from, to)
                } else {
                    line.replacen(from, to, 1)
                };
                bound_append(&mut out, value.as_bytes(), cap)?;
                bound_append(&mut out, b"\n", cap)?;
            }
        }
        "awk" => {
            let [script] = args else {
                return Ok(usage());
            };
            if !matches!(script.as_str(), "{print $1}" | "{print $2}" | "{print NF}") {
                return Ok(usage());
            }
            for row in rows {
                cancelled(cancel)?;
                let line = match std::str::from_utf8(strip_lf(row)) {
                    Ok(v) => v,
                    Err(_) => return Ok(shell::failure(2, "awk: UTF-8 required")),
                };
                let mut fields = line.split_whitespace();
                if script == "{print NF}" {
                    bound_append(&mut out, fields.count().to_string().as_bytes(), cap)?;
                } else {
                    bound_append(
                        &mut out,
                        fields
                            .nth(usize::from(script == "{print $2}"))
                            .unwrap_or("")
                            .as_bytes(),
                        cap,
                    )?;
                }
                bound_append(&mut out, b"\n", cap)?;
            }
        }
        _ => return Ok(usage()),
    };
    Ok(success(out))
}

fn transform_stage(
    plan: Plan,
    upstream: Vec<u8>,
    index: (usize, usize),
    limits: PipelineLimits,
    history: &[String],
    available: &[&str],
    cancel: &(impl Fn() -> bool + Sync),
) -> Result<Stage, ShellError> {
    let input = plan.fixed_input.unwrap_or(upstream);
    cancelled(cancel)?;
    let mut output = if shell::BUILTINS.contains(&plan.name.as_str()) {
        shell::builtin(&plan.name, &plan.args, &plan.env, history, available)
    } else if plan.name == "tee" && plan.tee_path.is_none() {
        usage()
    } else {
        utility(&plan.name, &plan.args, &input, limits.bytes, cancel)?
    };
    if output.stdout.len() > limits.bytes || output.stderr.len() > limits.bytes {
        return Err(shell::error("OUTPUT_LIMIT", 0));
    }
    let (stdout_bytes, stderr_bytes) = (output.stdout.len(), output.stderr.len());
    let mut writes = Vec::new();
    if let Some((path, append)) = plan.tee_path {
        writes.push(Write {
            path,
            bytes: output.stdout.clone(),
            append,
        });
    }
    if let Some((path, append)) = plan.stdout_path {
        writes.push(Write {
            path,
            bytes: std::mem::take(&mut output.stdout),
            append,
        });
    }
    if let Some(path) = plan.stderr_path {
        writes.push(Write {
            path,
            bytes: std::mem::take(&mut output.stderr),
            append: false,
        });
    }
    cancelled(cancel)?;
    Ok(Stage {
        receipt: StageReceipt {
            job: index.0,
            stage: index.1,
            command: plan.name,
            status: output.status,
            stdin_bytes: input.len(),
            stdout_bytes,
            stderr_bytes,
            pipe_bytes: 0,
            backpressure_waits: None,
            transport: "BOUNDED_SERIAL_BUFFER",
            classification: VIRTUAL_METHOD,
        },
        output,
        writes,
    })
}

#[cfg(not(target_arch = "wasm32"))]
type Pipe = (Option<Receiver<Vec<u8>>>, Option<SyncSender<Vec<u8>>>);

#[cfg(not(target_arch = "wasm32"))]
fn native_stage(
    plan: Plan,
    endpoints: Pipe,
    index: (usize, usize),
    limits: PipelineLimits,
    history: &[String],
    available: &[&str],
    cancel: &(impl Fn() -> bool + Sync),
) -> Result<Stage, ShellError> {
    let (rx, tx) = endpoints;
    let upstream = if let Some(receiver) = rx {
        receive(receiver, limits.bytes, cancel)?
    } else {
        Vec::new()
    };
    let mut stage = transform_stage(plan, upstream, index, limits, history, available, cancel)?;
    stage.receipt.transport = "BOUNDED_MEMORY_CHANNEL";
    if let Some(sender) = tx {
        let (bytes, waits) = send(sender, &stage.output.stdout, limits, cancel)?;
        stage.receipt.pipe_bytes = bytes;
        stage.receipt.backpressure_waits = Some(waits);
        stage.output.stdout.clear();
    }
    cancelled(cancel)?;
    Ok(stage)
}

fn serial_job(
    jobs: Vec<Plan>,
    job_index: usize,
    limits: PipelineLimits,
    history: &[String],
    available: &[&str],
    cancel: &(impl Fn() -> bool + Sync),
) -> Result<Vec<Stage>, ShellError> {
    let mut upstream = Vec::new();
    let count = jobs.len();
    let mut done = Vec::with_capacity(count);
    for (stage_index, job) in jobs.into_iter().enumerate() {
        let mut stage = transform_stage(
            job,
            upstream,
            (job_index, stage_index),
            limits,
            history,
            available,
            cancel,
        )?;
        upstream = if stage_index + 1 < count {
            let buffer = std::mem::take(&mut stage.output.stdout);
            stage.receipt.pipe_bytes = buffer.len();
            buffer
        } else {
            Vec::new()
        };
        done.push(stage);
    }
    Ok(done)
}

#[cfg(not(target_arch = "wasm32"))]
fn native_job(
    jobs: Vec<Plan>,
    job_index: usize,
    limits: PipelineLimits,
    history: &[String],
    available: &[&str],
    cancel: &(impl Fn() -> bool + Sync),
) -> Result<Vec<Stage>, ShellError> {
    thread::scope(|scope| {
        let mut previous = None;
        let mut handles = Vec::new();
        let count = jobs.len();
        for (stage_index, job) in jobs.into_iter().enumerate() {
            let rx = previous.take();
            let tx = if stage_index + 1 < count {
                let (tx, rx) = mpsc::sync_channel(limits.channel_frames);
                previous = Some(rx);
                Some(tx)
            } else {
                None
            };
            handles.push(scope.spawn(move || {
                native_stage(
                    job,
                    (rx, tx),
                    (job_index, stage_index),
                    limits,
                    history,
                    available,
                    cancel,
                )
            }));
        }
        let mut done = Vec::new();
        // Explicitly join all workers, including after failures. No unchecked panics
        // or detached workers can leak from a failed transactional job.
        let mut first_failure = None;
        for worker in handles {
            match worker.join() {
                Ok(Ok(stage)) => done.push(stage),
                Ok(Err(e)) => {
                    first_failure.get_or_insert(e);
                }
                Err(_) => {
                    first_failure.get_or_insert(shell::error("PIPE_WORKER_PANIC", 0));
                }
            }
        }
        if let Some(problem) = first_failure {
            Err(problem)
        } else {
            Ok(done)
        }
    })
}

fn preflight(program: &shell::Program, available: &[&str]) -> Result<(), ShellError> {
    for job in &program.jobs {
        for cmd in &job.stages {
            if cmd
                .name
                .as_ref()
                .is_some_and(|n| !available.contains(&n.as_str()))
            {
                return Err(shell::error("UNSUPPORTED_COMMAND", 0));
            }
            if cmd.redirects.iter().any(|r| shell::has_glob(&r.target))
                || cmd.assignments.iter().any(|x| shell::has_glob(&x.value))
            {
                return Err(shell::error("UNSUPPORTED_CONTEXT_GLOB", 0));
            }
        }
    }
    Ok(())
}

/// Static grammar and name admission only: never expands input or executes a utility.
pub fn supports(source: &str) -> Result<(), ShellError> {
    preflight(&shell::parse(source)?, &all_names())
}

/// Parse one explicitly allowed VFS command into literal arguments.
/// The caller must still apply its own policy to that command and argv.
pub fn direct_argv(source: &str, allowed: &[&str]) -> Result<Vec<String>, ShellError> {
    let ast = shell::parse(source)?;
    let [job] = ast.jobs.as_slice() else {
        return Err(shell::error("DIRECT_REQUIRES_ONE_JOB", 0));
    };
    let [command] = job.stages.as_slice() else {
        return Err(shell::error("DIRECT_REQUIRES_ONE_STAGE", 0));
    };
    let name = command
        .name
        .as_deref()
        .ok_or(shell::error("DIRECT_REQUIRES_COMMAND", 0))?;
    if !allowed.contains(&name) || !command.assignments.is_empty() || !command.redirects.is_empty()
    {
        return Err(shell::error("DIRECT_ARGUMENTS_OR_COMMAND_REFUSED", 0));
    }
    let mut argv = vec![name.to_owned()];
    for Word(atoms) in &command.args {
        let mut value = String::new();
        for atom in atoms {
            let Atom::Literal(text, _) = atom else {
                return Err(shell::error("DIRECT_REQUIRES_LITERAL_ARGV", 0));
            };
            value.push_str(text);
        }
        argv.push(value);
    }
    Ok(argv)
}

/// Use bounded synchronous channels natively and a serial bounded buffer on wasm32.
pub fn execute(
    source: &str,
    state: &mut Shell,
    fs: &mut Vfs,
    limits: PipelineLimits,
    cancel: impl Fn() -> bool + Sync,
) -> Result<PipelineResult, ShellError> {
    execute_transport(
        source,
        state,
        fs,
        limits,
        cancel,
        cfg!(target_arch = "wasm32"),
    )
}

/// Explicitly exercise browser-equivalent single-thread transport on native test hosts.
pub fn execute_buffered(
    source: &str,
    state: &mut Shell,
    fs: &mut Vfs,
    limits: PipelineLimits,
    cancel: impl Fn() -> bool + Sync,
) -> Result<PipelineResult, ShellError> {
    execute_transport(source, state, fs, limits, cancel, true)
}

fn execute_transport(
    source: &str,
    state: &mut Shell,
    fs: &mut Vfs,
    limits: PipelineLimits,
    cancel: impl Fn() -> bool + Sync,
    buffered: bool,
) -> Result<PipelineResult, ShellError> {
    let limits = limits.validate()?;
    let ast = shell::parse(source)?;
    let available = all_names();
    preflight(&ast, &available)?;
    cancelled(&cancel)?;
    let mut trial = state.clone();
    let mut vfs = fs.clone();
    trial.remember(source);
    let mut terminal = ShellResult {
        status: trial.status,
        ..ShellResult::default()
    };
    let mut receipts = Vec::new();
    for (job_index, job) in ast.jobs.iter().enumerate() {
        cancelled(&cancel)?;
        if !shell::should_run(job.condition, trial.status) {
            continue;
        }
        if job.stages[0].name.is_none() {
            trial.environment = trial.assigned(&job.stages[0].assignments)?;
            trial.status = 0;
            terminal.status = 0;
            continue;
        }
        let jobs: Vec<_> = job
            .stages
            .iter()
            .map(|cmd| plan(cmd, &trial, &vfs, limits.bytes))
            .collect::<Result<_, _>>()?;
        let outcomes = if buffered {
            serial_job(jobs, job_index, limits, &trial.history, &available, &cancel)?
        } else {
            #[cfg(not(target_arch = "wasm32"))]
            {
                native_job(jobs, job_index, limits, &trial.history, &available, &cancel)?
            }
            #[cfg(target_arch = "wasm32")]
            {
                return Err(shell::error("NATIVE_PIPE_TRANSPORT_UNAVAILABLE", 0));
            }
        };
        let mut status = 0;
        for Stage {
            receipt,
            output,
            writes,
        } in outcomes
        {
            if !limits.pipefail || output.status != 0 {
                status = output.status;
            }
            for w in writes {
                cancelled(&cancel)?;
                vfs.write_file(&w.path, &w.bytes, w.append)
                    .map_err(|_| shell::error("VFS_WRITE_REFUSED", 0))?;
            }
            shell::append(&mut terminal.stdout, &output.stdout, limits.bytes)?;
            shell::append(&mut terminal.stderr, &output.stderr, limits.bytes)?;
            terminal.clear |= output.clear;
            receipts.push(receipt);
        }
        trial.status = status;
        terminal.status = status;
    }
    cancelled(&cancel)?;
    *state = trial;
    *fs = vfs;
    Ok(PipelineResult {
        terminal,
        stages: receipts,
        pipefail: limits.pipefail,
        classification: VIRTUAL_METHOD,
    })
}
