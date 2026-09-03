//! Klemmen von Beckhoff Automation.
//!
//! Beckhoff kodiert die Typbezeichnung in die Produkt-Id: die oberen 16 Bit
//! sind die Typnummer, die unteren 16 Bit die Geraetefamilie. Aus
//! `0x07d8_3052` wird `0x07D8` = 2008 dezimal, also EL2008.

pub mod ek1100;
pub mod el1008;
pub mod el1809;
pub mod el2008;
pub mod el2622;
pub mod el2809;
pub mod el3054;
pub mod el3058;
pub mod el3204;
pub mod el3208;
pub mod el4004;
pub mod el4008;
pub mod el9110;

pub const HERSTELLER: &str = "Beckhoff";

/// Hersteller-Id von Beckhoff Automation, wie sie am Bus gemeldet wird.
pub const HERSTELLER_ID: u32 = 0x0000_0002;

/// Produkt-Id einer EL-Klemme aus ihrer Typnummer: `2008` → `0x07d8_3052`.
pub const fn el_produkt_id(typnummer: u32) -> u32 {
    (typnummer << 16) | 0x3052
}

/// Produkt-Id eines EK-Kopplers aus seiner Typnummer: `1100` → `0x044c_2c52`.
pub const fn ek_produkt_id(typnummer: u32) -> u32 {
    (typnummer << 16) | 0x2c52
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Die Rechnung gegen die in `docs/hardware.md` genannten Werte gehalten.
    #[test]
    fn produkt_ids_folgen_dem_beckhoff_schema() {
        assert_eq!(el_produkt_id(2008), 0x07d8_3052);
        assert_eq!(el_produkt_id(1809), 0x0711_3052);
        assert_eq!(el_produkt_id(1008), 0x03f0_3052);
        assert_eq!(el_produkt_id(2809), 0x0af9_3052);
        assert_eq!(el_produkt_id(2622), 0x0a3e_3052);
        assert_eq!(el_produkt_id(9110), 0x2396_3052);
        assert_eq!(el_produkt_id(3204), 0x0c84_3052);
        assert_eq!(el_produkt_id(4004), 0x0fa4_3052);
        assert_eq!(el_produkt_id(3054), 0x0bee_3052);
        assert_eq!(el_produkt_id(3058), 0x0bf2_3052);
        assert_eq!(el_produkt_id(3208), 0x0c88_3052);
        assert_eq!(el_produkt_id(4008), 0x0fa8_3052);
        assert_eq!(ek_produkt_id(1100), 0x044c_2c52);
    }
}
