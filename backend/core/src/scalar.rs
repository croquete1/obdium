use serde::{Deserialize, Serialize};
use std::{
    fmt,
    ops::{Add, Sub},
    str::FromStr,
};

#[derive(Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub enum Unit {
    Percent,
    Ratio,
    Celsius,
    Fahrenheit,
    Degrees,
    KiloPascal,
    Pascal,
    RPM,
    KilometersPerHour,
    MilesPerHour,
    GramsPerSecond,
    Volts,
    Seconds,
    Hours,
    Minutes,
    Kilometers,
    Meters,
    Miles,
    Feet,
    Milliampere,
    LitresPerHour,
    GallonsPerHour,
    NewtonMeters,
    FootPounds,
    KilogramsPerSecond,
    PartsPerMillion,
    MiligramsPerStroke,
    PSI,
    Unknown,
    #[default]
    NoData,
    Count,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct ParseUnitError;

impl FromStr for Unit {
    type Err = ParseUnitError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "%" => Ok(Unit::Percent),
            "ratio" => Ok(Unit::Ratio),
            "count" => Ok(Unit::Count),
            "°C" => Ok(Unit::Celsius),
            "°F" => Ok(Unit::Fahrenheit),
            "°" => Ok(Unit::Degrees),
            "kPa" => Ok(Unit::KiloPascal),
            "Pa" => Ok(Unit::Pascal),
            "RPM" => Ok(Unit::RPM),
            "km/h" => Ok(Unit::KilometersPerHour),
            "g/s" => Ok(Unit::GramsPerSecond),
            "V" => Ok(Unit::Volts),
            "s" => Ok(Unit::Seconds),
            "h" => Ok(Unit::Hours),
            "mins" => Ok(Unit::Minutes),
            "km" => Ok(Unit::Kilometers),
            "mA" => Ok(Unit::Milliampere),
            "L/h" => Ok(Unit::LitresPerHour),
            "Nm" => Ok(Unit::NewtonMeters),
            "Kg/s" => Ok(Unit::KilogramsPerSecond),
            "ppm" => Ok(Unit::PartsPerMillion),
            "mg/stroke" => Ok(Unit::MiligramsPerStroke),
            "PSI" => Ok(Unit::PSI),
            "mph" => Ok(Unit::MilesPerHour),
            "m" => Ok(Unit::Meters),
            "mi" => Ok(Unit::Miles),
            "ft" => Ok(Unit::Feet),
            "gal/h" => Ok(Unit::GallonsPerHour),
            "ft-lb" => Ok(Unit::FootPounds),
            _ => Err(ParseUnitError),
        }
    }
}

impl Unit {
    pub fn as_str(&self) -> &'static str {
        match self {
            Unit::Percent => "%",
            Unit::Ratio => "",
            Unit::Count => "count",
            Unit::Celsius => "°C",
            Unit::Fahrenheit => "°F",
            Unit::Degrees => "°",
            Unit::KiloPascal => "kPa",
            Unit::Pascal => "Pa",
            Unit::RPM => "RPM",
            Unit::KilometersPerHour => "km/h",
            Unit::GramsPerSecond => "g/s",
            Unit::Volts => "V",
            Unit::Seconds => "s",
            Unit::Hours => "h",
            Unit::Minutes => "mins",
            Unit::Kilometers => "km",
            Unit::Milliampere => "mA",
            Unit::LitresPerHour => "L/h",
            Unit::NewtonMeters => "Nm",
            Unit::KilogramsPerSecond => "Kg/s",
            Unit::PartsPerMillion => "ppm",
            Unit::MiligramsPerStroke => "mg/stroke",
            Unit::PSI => "PSI",
            Unit::MilesPerHour => "mph",
            Unit::Meters => "m",
            Unit::Miles => "mi",
            Unit::Feet => "ft",
            Unit::GallonsPerHour => "gal/h",
            Unit::FootPounds => "ft-lb",
            Unit::NoData => "NO DATA",
            Unit::Unknown => "",
        }
    }
}

#[derive(Clone, Default, Debug)]
pub struct Scalar {
    pub value: f32,
    pub unit: Unit,
}

impl fmt::Display for Scalar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.unit == Unit::NoData {
            return write!(f, "NO DATA");
        }

        write!(f, "{}{}", self.value, self.unit.as_str())
    }
}

// Doesn't matter what unit you are using.
impl Sub for Scalar {
    type Output = Scalar;

    fn sub(self, other: Self) -> Self::Output {
        Scalar::new(self.value - other.value, self.unit, None)
    }
}

// Doesn't matter what unit you are using.
impl Add for Scalar {
    type Output = Scalar;

    fn add(self, other: Self) -> Self::Output {
        Scalar::new(self.value + other.value, self.unit, None)
    }
}

// International foot, pound, standard gravity and US liquid gallon. Conversion
// factors agree with NIST SP 811, Appendix B.8. The legacy gal/h is US gallons.
const METRES_PER_FOOT: f64 = 0.3048;
const METRES_PER_MILE: f64 = 1609.344;
const NEWTONS_PER_POUND_FORCE: f64 = 0.453_592_37 * 9.806_65;
const PASCALS_PER_PSI: f64 = NEWTONS_PER_POUND_FORCE / (0.0254 * 0.0254);
const LITRES_PER_US_GALLON: f64 = 3.785_411_784;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Quantity {
    Distance,
    Speed,
    Duration,
    Flow,
    Torque,
    Pressure,
}

impl Unit {
    fn scale(self) -> Option<(Quantity, f64)> {
        use Unit::*;
        Some(match self {
            Meters => (Quantity::Distance, 1.0),
            Kilometers => (Quantity::Distance, 1000.0),
            Miles => (Quantity::Distance, METRES_PER_MILE),
            Feet => (Quantity::Distance, METRES_PER_FOOT),
            KilometersPerHour => (Quantity::Speed, 1000.0),
            MilesPerHour => (Quantity::Speed, METRES_PER_MILE),
            Seconds => (Quantity::Duration, 1.0),
            Minutes => (Quantity::Duration, 60.0),
            Hours => (Quantity::Duration, 3600.0),
            LitresPerHour => (Quantity::Flow, 1.0),
            GallonsPerHour => (Quantity::Flow, LITRES_PER_US_GALLON),
            NewtonMeters => (Quantity::Torque, 1.0),
            FootPounds => (Quantity::Torque, NEWTONS_PER_POUND_FORCE * METRES_PER_FOOT),
            Pascal => (Quantity::Pressure, 1.0),
            KiloPascal => (Quantity::Pressure, 1000.0),
            PSI => (Quantity::Pressure, PASCALS_PER_PSI),
            _ => return None,
        })
    }

    /// Convert between distinct, compatible units without narrowing custom PID values.
    pub fn convert_value(self, value: f64, target: Self) -> Option<f64> {
        if self == target || !value.is_finite() {
            return None;
        }
        let result = match (self, target) {
            (Self::Celsius, Self::Fahrenheit) => value * 1.8 + 32.0,
            (Self::Fahrenheit, Self::Celsius) => (value - 32.0) / 1.8,
            _ => {
                let (from, source_scale) = self.scale()?;
                let (to, target_scale) = target.scale()?;
                if from != to {
                    return None;
                }
                let scaled = value * (source_scale / target_scale);
                if value != 0.0 && scaled == 0.0 {
                    return None;
                }
                scaled
            }
        };
        result.is_finite().then_some(result)
    }
}

impl Scalar {
    pub fn convert(&self, target_unit: Unit) -> Option<Self> {
        let converted = self
            .unit
            .convert_value(f64::from(self.value), target_unit)?;
        let value = converted as f32;
        if !value.is_finite() || (converted != 0.0 && value == 0.0) {
            return None;
        }
        Some(Self {
            value,
            unit: target_unit,
        })
    }

    pub fn new(value: f32, unit: Unit, preferences: Option<UnitPreferences>) -> Self {
        let original = Self { value, unit };
        if let Some(preferences) = preferences {
            if let Some(converted) = original.convert(preferences.preferred_unit(unit)) {
                return converted;
            }
        }
        original
    }

    pub fn no_data() -> Self {
        Self {
            value: 0.0,
            unit: Unit::NoData,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnitPreferences {
    speed: Unit,
    distance: Unit,
    temperature: Unit,
    torque: Unit,
    pressure: Unit,
    flow_rate: Unit,
}

impl Default for UnitPreferences {
    /// Default global unit preferences
    /// The defaults can be changed here.
    fn default() -> Self {
        Self {
            speed: Unit::KilometersPerHour,
            distance: Unit::Kilometers,
            temperature: Unit::Celsius,
            torque: Unit::NewtonMeters,
            pressure: Unit::KiloPascal,
            flow_rate: Unit::LitresPerHour,
        }
    }
}

impl UnitPreferences {
    /// Each selected unit must describe the quantity of its own preference.
    pub fn has_matching_quantities(&self) -> bool {
        matches!(self.temperature, Unit::Celsius | Unit::Fahrenheit)
            && [
                (self.distance, Quantity::Distance),
                (self.speed, Quantity::Speed),
                (self.flow_rate, Quantity::Flow),
                (self.torque, Quantity::Torque),
                (self.pressure, Quantity::Pressure),
            ]
            .into_iter()
            .all(|(unit, quantity)| unit.scale().is_some_and(|(kind, _)| kind == quantity))
    }

    pub fn preferred_unit(&self, source: Unit) -> Unit {
        if matches!(source, Unit::Fahrenheit | Unit::Celsius) {
            return self.temperature;
        }
        match source.scale().map(|(quantity, _)| quantity) {
            Some(Quantity::Speed) => self.speed,
            Some(Quantity::Distance) => self.distance,
            Some(Quantity::Flow) => self.flow_rate,
            Some(Quantity::Torque) => self.torque,
            Some(Quantity::Pressure) => self.pressure,
            Some(Quantity::Duration) | None => source,
        }
    }

    pub fn speed(&self) -> &Unit {
        &self.speed
    }
    pub fn distance(&self) -> &Unit {
        &self.distance
    }
    pub fn temp(&self) -> &Unit {
        &self.temperature
    }
    pub fn torque(&self) -> &Unit {
        &self.torque
    }
    pub fn pressure(&self) -> &Unit {
        &self.pressure
    }
    pub fn flow_rate(&self) -> &Unit {
        &self.flow_rate
    }
    pub fn set_speed(&mut self, new: Unit) {
        self.speed = new;
    }
    pub fn set_distance(&mut self, new: Unit) {
        self.distance = new;
    }
    pub fn set_temp(&mut self, new: Unit) {
        self.temperature = new;
    }
    pub fn set_torque(&mut self, new: Unit) {
        self.torque = new;
    }
    pub fn set_pressure(&mut self, new: Unit) {
        self.pressure = new;
    }
    pub fn set_flow_rate(&mut self, new: Unit) {
        self.flow_rate = new;
    }
}

#[cfg(test)]
mod conversion_tests {
    use super::*;

    #[test]
    fn temperature_conversion_preserves_known_reference_points() {
        for (fahrenheit, celsius) in [(32.0, 0.0), (212.0, 100.0), (-40.0, -40.0)] {
            let converted = Scalar::new(fahrenheit, Unit::Fahrenheit, None)
                .convert(Unit::Celsius)
                .expect("supported conversion");
            assert_eq!(converted.unit, Unit::Celsius);
            assert!((converted.value - celsius).abs() < 0.001);
            let reversed = converted
                .convert(Unit::Fahrenheit)
                .expect("reverse conversion");
            assert!((reversed.value - fahrenheit).abs() < 0.001);
        }
    }

    #[test]
    fn distance_conversion_uses_international_foot() {
        let converted = Scalar::new(1.0, Unit::Kilometers, None)
            .convert(Unit::Feet)
            .expect("supported conversion");
        assert_eq!(converted.unit, Unit::Feet);
        assert!((converted.value - 3280.84).abs() < 0.01);
        let reversed = Scalar::new(1000.0, Unit::Feet, None)
            .convert(Unit::Kilometers)
            .expect("reverse conversion");
        assert_eq!(reversed.unit, Unit::Kilometers);
        assert!((reversed.value - 0.3048).abs() < 0.000001);
    }

    #[test]
    fn distance_and_speed_conversions_use_the_exact_international_mile() {
        let speed = Scalar::new(100.0, Unit::KilometersPerHour, None)
            .convert(Unit::MilesPerHour)
            .expect("supported speed conversion");
        assert_eq!(speed.unit, Unit::MilesPerHour);
        assert!((speed.value - 62.13712).abs() < 0.001);

        let reversed_speed = speed
            .convert(Unit::KilometersPerHour)
            .expect("reverse speed conversion");
        assert!((reversed_speed.value - 100.0).abs() < 0.001);

        let distance = Scalar::new(1.0, Unit::Kilometers, None)
            .convert(Unit::Miles)
            .expect("supported distance conversion");
        assert!((distance.value - 0.6213712).abs() < 0.000001);

        let reversed_distance = Scalar::new(1.0, Unit::Miles, None)
            .convert(Unit::Kilometers)
            .expect("reverse distance conversion");
        assert!((reversed_distance.value - 1.609344).abs() < 0.000001);
    }

    #[test]
    fn unit_preferences_apply_corrected_conversions() {
        let mut preferences = UnitPreferences::default();
        preferences.set_distance(Unit::Feet);
        let distance = Scalar::new(1.0, Unit::Kilometers, Some(preferences));
        assert_eq!(distance.unit, Unit::Feet);
        assert!((distance.value - 3280.84).abs() < 0.01);
        let temperature = Scalar::new(212.0, Unit::Fahrenheit, Some(preferences));
        assert_eq!(temperature.unit, Unit::Celsius);
        assert!((temperature.value - 100.0).abs() < 0.001);
        let missing = Scalar::no_data();
        assert!(missing.convert(Unit::Celsius).is_none());
    }

    #[test]
    fn converts_each_distance_pair_including_non_metric_sources() {
        let mile = [
            (Unit::Miles, 1.0),
            (Unit::Feet, 5280.0),
            (Unit::Kilometers, 1.609_344),
            (Unit::Meters, 1609.344),
        ];
        for (from, value) in mile {
            for (to, expected) in mile {
                if from != to {
                    let result = Scalar::new(value, from, None).convert(to).unwrap();
                    assert_eq!(result.unit, to);
                    assert!((result.value - expected).abs() < 0.0006);
                }
            }
        }
    }

    #[test]
    fn converts_pascals_directly_to_psi_and_back() {
        let psi = Scalar::new(101325.0, Unit::Pascal, None)
            .convert(Unit::PSI)
            .unwrap();
        assert!((psi.value - 14.695949).abs() < 0.00001);
        let back = psi.convert(Unit::Pascal).unwrap();
        assert!((back.value - 101325.0).abs() < 0.01);
    }

    #[test]
    fn pressure_conversion_preserves_a_standard_atmosphere() {
        let psi = Scalar::new(101.325, Unit::KiloPascal, None)
            .convert(Unit::PSI)
            .unwrap();
        assert!((psi.value - 14.695949).abs() < 0.00001);
    }

    #[test]
    fn unsupported_or_non_representable_conversions_do_not_fabricate_values() {
        for value in [f32::MAX, f32::INFINITY, f32::NAN] {
            assert!(Scalar::new(value, Unit::Kilometers, None)
                .convert(Unit::Meters)
                .is_none());
        }
        let tiny = Scalar::new(f32::from_bits(1), Unit::Pascal, None);
        assert!(tiny.convert(Unit::KiloPascal).is_none());
        assert!(Scalar::new(1.0, Unit::Degrees, None)
            .convert(Unit::Fahrenheit)
            .is_none());
        assert!(Scalar::new(1.0, Unit::Miles, None)
            .convert(Unit::Meters)
            .is_some());
    }
    #[test]
    fn double_precision_reference_points_do_not_narrow_or_cross_quantities() {
        for (from, value, to, expected) in [
            (Unit::PSI, 1.0, Unit::Pascal, 6894.75729316836),
            (
                Unit::FootPounds,
                1.0,
                Unit::NewtonMeters,
                1.3558179483314004,
            ),
            (Unit::GallonsPerHour, 1.0, Unit::LitresPerHour, 3.785411784),
            (Unit::Celsius, -40.0, Unit::Fahrenheit, -40.0),
            (Unit::Hours, 0.125, Unit::Seconds, 450.0),
            (Unit::Miles, 1e90, Unit::Feet, 5.28e93),
        ] {
            let result = from.convert_value(value, to).unwrap();
            assert!((result - expected).abs() <= expected.abs() * 1e-14);
            let reverse = to.convert_value(result, from).unwrap();
            assert!((reverse - value).abs() <= value.abs() * 1e-14);
        }
        assert_eq!(
            Unit::Fahrenheit.convert_value(32.0, Unit::Celsius),
            Some(0.0)
        );
        assert_eq!(Unit::Pascal.convert_value(0.0, Unit::PSI), Some(0.0));
        assert!(Unit::PSI.convert_value(f64::MAX, Unit::Pascal).is_none());
        assert!(Unit::Pascal
            .convert_value(f64::from_bits(1), Unit::KiloPascal)
            .is_none());
        assert!(Unit::Miles.convert_value(1.0, Unit::MilesPerHour).is_none());
        assert!(Unit::Degrees.convert_value(90.0, Unit::Celsius).is_none());
        assert_eq!(
            UnitPreferences::default().preferred_unit(Unit::Degrees),
            Unit::Degrees
        );
    }
}
