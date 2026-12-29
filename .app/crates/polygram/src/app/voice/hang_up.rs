//! Звук завершения звонка: три коротких гудка, как в телефоне.
//!
//! Помощник голоса закрывается сразу вместе с микрофоном, поэтому гудки играет само приложение.

use std::sync::OnceLock;

const RATE: u32 = 24_000;
/// Та же нота, что у гудков в начале звонка.
const TONE: f32 = 425.0;
const VOLUME: f32 = 0.2;
const BEEPS: usize = 3;
const BEEP: f32 = 0.18;
const PAUSE: f32 = 0.16;
/// Плавные края: без них каждый гудок щёлкал бы.
const EDGE: f32 = 0.015;

fn wave() -> Vec<u8> {
    let (beep, pause, edge) = ((RATE as f32 * BEEP) as usize, (RATE as f32 * PAUSE) as usize, RATE as f32 * EDGE);
    let mut sound = Vec::new();
    for _ in 0..BEEPS {
        for index in 0..beep {
            let fade = (index as f32 / edge).min((beep - index) as f32 / edge).min(1.0);
            let angle = std::f32::consts::TAU * TONE * index as f32 / RATE as f32;
            sound.extend(((f32::from(i16::MAX) * VOLUME * fade * angle.sin()) as i16).to_le_bytes());
        }
        sound.resize(sound.len() + pause * 2, 0);
    }
    let size = sound.len() as u32;
    let mut file = Vec::with_capacity(sound.len() + 44);
    file.extend(b"RIFF");
    file.extend((36 + size).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16_u32.to_le_bytes());
    // PCM, один канал, 16 бит.
    file.extend(1_u16.to_le_bytes());
    file.extend(1_u16.to_le_bytes());
    file.extend(RATE.to_le_bytes());
    file.extend((RATE * 2).to_le_bytes());
    file.extend(2_u16.to_le_bytes());
    file.extend(16_u16.to_le_bytes());
    file.extend(b"data");
    file.extend(size.to_le_bytes());
    file.extend(sound);
    file
}

/// Играет в фоне и окно не задерживает.
pub(crate) fn play() {
    // Windows читает звук, пока он играет, поэтому он живёт до конца работы программы.
    static SOUND: OnceLock<Vec<u8>> = OnceLock::new();
    let sound = SOUND.get_or_init(wave);
    #[cfg(all(windows, not(test)))]
    {
        #[link(name = "winmm")]
        unsafe extern "system" {
            fn PlaySoundW(sound: *const u8, module: *mut std::ffi::c_void, flags: u32) -> i32;
        }
        const ASYNC: u32 = 1;
        const NO_DEFAULT: u32 = 2;
        const MEMORY: u32 = 4;
        unsafe { PlaySoundW(sound.as_ptr(), std::ptr::null_mut(), ASYNC | NO_DEFAULT | MEMORY) };
    }
    #[cfg(any(not(windows), test))]
    let _ = sound;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_short_beeps_make_a_correct_sound_file() {
        let file = wave();
        let number = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().unwrap()) as usize;
        assert_eq!((&file[..4], number(4), number(40)), (&b"RIFF"[..], file.len() - 8, file.len() - 44));
        let samples: Vec<i32> = file[44..].chunks(2).map(|pair| i16::from_le_bytes([pair[0], pair[1]]).into()).collect();
        assert!((0.9..1.1).contains(&(samples.len() as f32 / RATE as f32)), "звук короткий");
        let loud = |part: &[i32]| part.iter().any(|sample| sample.abs() > 5_000);
        let parts: Vec<bool> = samples.chunks((RATE as f32 * (BEEP + PAUSE)) as usize).map(|part| loud(part) && part.ends_with(&[0; 100])).collect();
        assert_eq!(parts, [true; BEEPS]);
        assert!(samples.windows(2).all(|pair| (pair[0] - pair[1]).abs() < 1_000), "без щелчков");
    }
}
