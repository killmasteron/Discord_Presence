//! Fechas civiles sin dependencias (algoritmos de Howard Hinnant, calendario gregoriano
//! proléptico). El núcleo trabaja en milisegundos Unix UTC; la hora local se obtiene con
//! un desfase en minutos que inyecta el shell (`LocalOffset`), de modo que todo lo que
//! depende de la zona horaria se prueba con desfases fijos.

/// Milisegundos en un minuto.
pub const MINUTE_MS: i64 = 60_000;
/// Milisegundos en un día.
pub const DAY_MS: i64 = 86_400_000;

/// Desfase de la hora local respecto a UTC en un instante dado (horario de verano
/// incluido). El shell lo implementa con la API de Windows.
pub trait LocalOffset: Send + Sync {
    /// Minutos que hay que sumar a UTC para obtener la hora local en `utc_ms`.
    fn offset_minutes(&self, utc_ms: i64) -> i32;
}

/// Desfase fijo (pruebas, o UTC).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FixedOffset(pub i32);

impl LocalOffset for FixedOffset {
    fn offset_minutes(&self, _utc_ms: i64) -> i32 {
        self.0
    }
}

/// Fecha y hora civiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Civil {
    /// Año.
    pub year: i64,
    /// Mes (1–12).
    pub month: u32,
    /// Día del mes (1–31).
    pub day: u32,
    /// Hora (0–23).
    pub hour: u32,
    /// Minuto (0–59).
    pub minute: u32,
    /// Segundo (0–59).
    pub second: u32,
    /// Día de la semana ISO (1 = lunes … 7 = domingo).
    pub weekday: u32,
}

/// Días desde 1970-01-01 de una fecha civil.
pub fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = i64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Fecha civil de un número de días desde 1970-01-01.
pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    // `day` ∈ 1..=31 y `month` ∈ 1..=12 por construcción.
    (
        year,
        u32::try_from(month).unwrap_or(1),
        u32::try_from(day).unwrap_or(1),
    )
}

/// Día de la semana ISO (1 = lunes) de un número de días desde 1970-01-01 (jueves).
pub fn weekday_from_days(days: i64) -> u32 {
    u32::try_from((days + 3).rem_euclid(7) + 1).unwrap_or(1)
}

/// Descompone milisegundos locales (UTC + desfase) en fecha y hora civiles.
pub fn civil_from_local_ms(local_ms: i64) -> Civil {
    let days = local_ms.div_euclid(DAY_MS);
    let ms_of_day = local_ms.rem_euclid(DAY_MS);
    let (year, month, day) = civil_from_days(days);
    let secs = ms_of_day / 1000;
    Civil {
        year,
        month,
        day,
        hour: u32::try_from(secs / 3600).unwrap_or(0),
        minute: u32::try_from(secs / 60 % 60).unwrap_or(0),
        second: u32::try_from(secs % 60).unwrap_or(0),
        weekday: weekday_from_days(days),
    }
}

/// Instante en hora local, con utilidades de calendario.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalInstant {
    /// Milisegundos UTC.
    pub utc_ms: i64,
    /// Desfase local en minutos en ese instante.
    pub offset_minutes: i32,
}

impl LocalInstant {
    /// Construye el instante con el desfase que indique `offset`.
    pub fn new(utc_ms: i64, offset: &dyn LocalOffset) -> Self {
        Self {
            utc_ms,
            offset_minutes: offset.offset_minutes(utc_ms),
        }
    }

    /// Milisegundos «locales» (UTC desplazado).
    pub fn local_ms(&self) -> i64 {
        self.utc_ms + i64::from(self.offset_minutes) * MINUTE_MS
    }

    /// Fecha y hora civiles locales.
    pub fn civil(&self) -> Civil {
        civil_from_local_ms(self.local_ms())
    }

    /// Minuto del día local (0–1439).
    pub fn minute_of_day(&self) -> u32 {
        let c = self.civil();
        c.hour * 60 + c.minute
    }

    /// Medianoche local de hoy, en UTC (con el desfase actual).
    pub fn local_midnight_utc(&self) -> i64 {
        let local = self.local_ms();
        local - local.rem_euclid(DAY_MS) - i64::from(self.offset_minutes) * MINUTE_MS
    }
}

/// Fecha UTC `AAAAMMDD` (nombres de copias de seguridad).
pub fn utc_date_stamp(utc_ms: i64) -> String {
    let (y, m, d) = civil_from_days(utc_ms.div_euclid(DAY_MS));
    format!("{y:04}{m:02}{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn known_dates() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 3, 1), 11_017);
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        assert_eq!(civil_from_days(20_427), (2025, 12, 5));
        // 05/12/2026 fue sábado.
        assert_eq!(weekday_from_days(days_from_civil(2026, 12, 5)), 6);
        assert_eq!(weekday_from_days(0), 4, "1970-01-01 fue jueves");
    }

    #[test]
    fn local_instant_applies_the_offset() {
        // 2026-12-05 23:30 UTC = 2026-12-06 00:30 en UTC+1.
        let utc = days_from_civil(2026, 12, 5) * DAY_MS + (23 * 60 + 30) * MINUTE_MS;
        let t = LocalInstant::new(utc, &FixedOffset(60));
        let c = t.civil();
        assert_eq!(
            (c.year, c.month, c.day, c.hour, c.minute),
            (2026, 12, 6, 0, 30)
        );
        assert_eq!(c.weekday, 7);
        assert_eq!(t.minute_of_day(), 30);
        assert_eq!(t.local_midnight_utc(), utc - 30 * MINUTE_MS);
        assert_eq!(utc_date_stamp(utc), "20261205");
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn civil_roundtrip(days in -1_000_000i64..1_000_000) {
            let (y, m, d) = civil_from_days(days);
            prop_assert_eq!(days_from_civil(y, m, d), days);
            prop_assert!((1..=12).contains(&m) && (1..=31).contains(&d));
        }

        #[test]
        fn weekdays_advance_by_one(days in -1_000_000i64..1_000_000) {
            let a = weekday_from_days(days);
            let b = weekday_from_days(days + 1);
            prop_assert_eq!(b, a % 7 + 1);
        }
    }
}
