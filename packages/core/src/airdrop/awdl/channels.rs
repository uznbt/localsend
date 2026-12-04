//! 802.11 channel numbers and their centre frequencies.

/// The channels AWDL uses to meet: 2.4 GHz channel 6 and 5 GHz channels 44 and
/// 149. All three are non-DFS, so a monitor interface can switch to them
/// without waiting for a radar check.
pub const SOCIAL_CHANNELS: [u8; 3] = [6, 44, 149];

/// Centre frequency of a 2.4 GHz or 5 GHz channel.
pub fn frequency(channel: u8) -> Option<u32> {
    match channel {
        1..=13 => Some(2407 + 5 * u32::from(channel)),
        14 => Some(2484),
        36..=177 => Some(5000 + 5 * u32::from(channel)),
        _ => None,
    }
}

/// Channel number of a 2.4 GHz or 5 GHz centre frequency.
pub fn channel(frequency: u32) -> Option<u8> {
    let channel = match frequency {
        2484 => 14,
        2412..=2472 => (frequency - 2407) / 5,
        4910..=4980 => (frequency - 4000) / 5,
        5000..=5895 => (frequency - 5000) / 5,
        5955..=7115 => (frequency - 5950) / 5,
        _ => return None,
    };
    u8::try_from(channel).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn social_channels_have_frequencies() {
        assert_eq!(frequency(6), Some(2437));
        assert_eq!(frequency(44), Some(5220));
        assert_eq!(frequency(149), Some(5745));
        assert_eq!(frequency(1), Some(2412));
        assert_eq!(frequency(14), Some(2484));
        assert_eq!(frequency(0), None);
        assert_eq!(frequency(200), None);
    }

    #[test]
    fn frequency_and_channel_round_trip() {
        for number in [1u8, 6, 11, 14, 36, 44, 100, 149, 165] {
            let frequency = frequency(number).unwrap();
            assert_eq!(super::channel(frequency), Some(number));
        }
    }
}
