//! Ce que l'ordinateur peut prêter à Android : processeurs et mémoire.

/// L'ordinateur, lu une fois à l'ouverture de la fenêtre des comptes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pc {
    /// Processeurs logiques.
    pub cores: usize,
    /// Mémoire, en Go ; `None` si Windows ne la dit pas.
    pub ram_gb: Option<u32>,
}

impl Pc {
    pub fn read() -> Pc {
        Pc {
            cores: cores(),
            ram_gb: ram_bytes().map(gigabytes),
        }
    }
}

pub fn cores() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get())
}

/// En Go, arrondi : Windows annonce un peu moins que les barrettes installées.
pub fn gigabytes(bytes: u64) -> u32 {
    const GB: u64 = 1 << 30;
    u32::try_from((bytes + GB / 2) / GB).unwrap_or(u32::MAX)
}

#[cfg(windows)]
fn ram_bytes() -> Option<u64> {
    /// `MEMORYSTATUSEX`.
    #[repr(C)]
    struct MemoryStatus {
        length: u32,
        load: u32,
        total: u64,
        others: [u64; 6],
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalMemoryStatusEx(status: *mut MemoryStatus) -> i32;
    }
    let mut status = MemoryStatus {
        length: std::mem::size_of::<MemoryStatus>() as u32,
        load: 0,
        total: 0,
        others: [0; 6],
    };
    // SÛRETÉ : la structure a la forme et la taille annoncées, et vit pendant l'appel.
    let read = unsafe { GlobalMemoryStatusEx(&mut status) } != 0;
    read.then_some(status.total)
}

#[cfg(not(windows))]
fn ram_bytes() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_is_rounded_to_the_installed_size() {
        assert_eq!(gigabytes(34_282_000_000), 32);
        assert_eq!(gigabytes(8_437_000_000), 8);
        assert_eq!(gigabytes(0), 0);
    }

    /// La vraie lecture, sur le Windows des essais.
    #[cfg(windows)]
    #[test]
    fn windows_tells_its_memory() {
        assert!(Pc::read().ram_gb.is_some_and(|gb| (1..=4096).contains(&gb)));
    }
}
