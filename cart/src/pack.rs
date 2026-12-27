//! Parallel encoding for the packer only. Each worker owns one Zstd context.
use crate::zstd::CHUNK;
use anyhow::{Context, Result, ensure};
use crossbeam_channel::{Receiver, Sender, bounded};
use std::{
    collections::VecDeque,
    fs::File,
    io::{self, BufWriter, Read, Write},
    path::Path,
    thread,
};
use zstd::{bulk::Compressor, zstd_safe::CParameter};

#[derive(Clone, Copy)]
pub struct PackOptions {
    /// Zstd compression level for all directory and file frames.
    pub level: i32,
    /// Maximum concurrent compression jobs, capped at the available physical cores.
    pub jobs: usize,
}

fn physical_cores() -> usize {
    let physical = num_cpus::get_physical().max(1);
    thread::available_parallelism().map_or(physical, |n| physical.min(n.get()))
}

impl Default for PackOptions {
    fn default() -> Self {
        Self {
            level: 22,
            jobs: physical_cores(),
        }
    }
}

type Compressed = io::Result<Vec<u8>>;
struct Job {
    data: Vec<u8>,
    result: Sender<Compressed>,
}

impl PackOptions {
    pub(crate) fn check(self) -> Result<()> {
        let max = zstd::zstd_safe::max_c_level();
        ensure!(
            (1..=max).contains(&self.level),
            "expected --level 1 through {max}"
        );
        ensure!(self.jobs > 0, "expected a positive --jobs count");
        Ok(())
    }

    pub(crate) fn write(
        self,
        root: &Path,
        out: impl Write,
        directory: Vec<u8>,
        files: &[(String, u64)],
    ) -> Result<()> {
        let frames = directory.len().div_ceil(CHUNK)
            + files
                .iter()
                .map(|(_, size)| size.div_ceil(CHUNK as u64).max(1) as usize)
                .sum::<usize>();
        let workers = self.jobs.min(physical_cores()).min(frames);
        let mut out = BufWriter::new(out);
        thread::scope(|scope| {
            let (submit, queue) = bounded::<Job>(workers);
            for _ in 0..workers {
                let mut encoder = Compressor::new(self.level)?;
                encoder.set_parameter(CParameter::ChecksumFlag(true))?;
                let jobs = queue.clone();
                thread::Builder::new().spawn_scoped(scope, move || {
                    for job in jobs {
                        if job.result.send(encoder.compress(&job.data)).is_err() {
                            break; // The writer stopped on an earlier error.
                        }
                    }
                })?;
            }
            drop(queue);

            // One slot per frame lets a later job finish even when the writer
            // is waiting for a slower earlier frame. Bound the entire window,
            // including completed results, independently of the cart size.
            let mut pending = VecDeque::new();
            let mut append = |slot: Receiver<Compressed>| -> Result<()> {
                out.write_all(&slot.recv().context("compression worker stopped")??)?;
                Ok(())
            };
            frames_in_order(root, directory, files, |data| {
                if pending.len() == 4 * workers {
                    append(pending.pop_front().unwrap())?;
                }
                let (result, slot) = bounded(1);
                submit
                    .send(Job { data, result })
                    .context("compression workers stopped")?;
                pending.push_back(slot);
                Ok(())
            })?;
            drop(submit);
            for slot in pending {
                append(slot)?;
            }
            out.flush()?;
            Ok(())
        })
    }
}

fn frames_in_order(
    root: &Path,
    directory: Vec<u8>,
    files: &[(String, u64)],
    mut submit: impl FnMut(Vec<u8>) -> Result<()>,
) -> Result<()> {
    for part in directory.chunks(CHUNK) {
        submit(part.to_vec())?;
    }
    drop(directory);
    for (name, size) in files {
        let path = root.join(name);
        if name.ends_with(".ktx2") {
            let bytes =
                crate::ktx::normalize(&path).with_context(|| format!("invalid texture {name}"))?;
            ensure!(
                bytes.len() as u64 == *size,
                "texture changed while packing {name}"
            );
            for part in bytes.chunks(CHUNK) {
                submit(part.to_vec())?;
            }
            continue;
        }
        let mut src = File::open(path).with_context(|| format!("cannot open {name}"))?;
        let mut left = *size;
        // Empty files still have one checked frame.
        loop {
            let n = left.min(CHUNK as u64) as usize;
            let mut data = vec![0; n];
            src.read_exact(&mut data)
                .with_context(|| format!("cannot read {name}"))?;
            submit(data)?;
            left -= n as u64;
            if left == 0 {
                break;
            }
        }
        ensure!(
            src.read(&mut [0])? == 0,
            "file changed while packing {name}"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changed_input_or_full_output_stops_the_workers() -> Result<()> {
        let root = tempfile::tempdir()?;
        std::fs::write(root.path().join("asset"), b"abc")?;
        let pack = PackOptions { jobs: 2, level: 7 };
        let mut files = vec![("asset".into(), 3); 32];
        for size in [2, 4] {
            files.last_mut().unwrap().1 = size;
            let err = pack
                .write(root.path(), io::sink(), vec![0], &files)
                .unwrap_err();
            assert!(err.to_string().contains("asset"));
        }
        // Fill the writer's buffer while there are still jobs in flight.
        files = vec![("asset".into(), 3); 600];
        let empty: &mut [u8] = &mut [];
        let err = pack.write(root.path(), empty, vec![0], &files).unwrap_err();
        assert_eq!(
            err.downcast_ref::<io::Error>().unwrap().kind(),
            io::ErrorKind::WriteZero
        );
        Ok(())
    }

    #[test]
    fn reject_invalid_limits() {
        let mut options = PackOptions::default();
        assert!(options.check().is_ok());
        for level in [-1, 0, 23] {
            options.level = level;
            assert!(options.check().is_err());
        }
        assert!(PackOptions { jobs: 0, level: 7 }.check().is_err());
    }
}
