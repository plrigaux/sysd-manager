use base::enums::UnitDBusLevel;
use flagset::FlagSet;
use std::{
    cell::Cell,
    collections::HashMap,
    hash::{Hash, Hasher},
};
use systemd::{UnitProperties, UnitPropertiesFlags, data::UnitInfo};

#[derive(Debug, Clone)]
pub(super) struct UnitKey {
    level: UnitDBusLevel,
    unit_name: String,
    update_properties: Cell<UnitProperties>,
}

impl UnitKey {
    pub(super) fn new(unit: &UnitInfo) -> Self {
        Self::new_string(unit.dbus_level(), unit.primary())
    }

    pub(super) fn new_string(level: UnitDBusLevel, primary: String) -> Self {
        let f = FlagSet::<UnitPropertiesFlags>::empty();
        Self::new_string_flags(level, primary, f)
    }

    fn new_string_flags(
        level: UnitDBusLevel,
        unit_name: String,
        flags: impl Into<FlagSet<UnitPropertiesFlags>>,
    ) -> Self {
        UnitKey {
            level,
            unit_name,
            update_properties: Cell::new(UnitProperties(flags.into())),
        }
    }

    pub(super) fn intersec(&self, flags: impl Into<FlagSet<UnitPropertiesFlags>>) {
        let flags = self.update_properties.get().0 & flags;
        self.update_properties.set(UnitProperties(flags));
    }

    pub(super) fn level(&self) -> UnitDBusLevel {
        self.level
    }

    pub(super) fn unit_names(&self) -> &str {
        &self.unit_name
    }

    pub(super) fn update_properties(&self) -> UnitProperties {
        self.update_properties.get()
    }
}

impl PartialEq for UnitKey {
    fn eq(&self, other: &UnitKey) -> bool {
        self.level == other.level && self.unit_name == other.unit_name
    }
}

impl Eq for UnitKey {}

#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash)]
pub(super) struct UnitKeyRef<'a> {
    level: UnitDBusLevel,
    primary: &'a str,
}

pub(super) trait UnitKeyInterface {
    fn as_key_ref(&self) -> UnitKeyRef<'_>;
}

impl UnitKeyInterface for UnitKey {
    fn as_key_ref(&self) -> UnitKeyRef<'_> {
        UnitKeyRef {
            level: self.level,
            primary: self.unit_name.as_str(),
        }
    }
}

impl<'a> UnitKeyInterface for UnitKeyRef<'a> {
    fn as_key_ref(&self) -> UnitKeyRef<'_> {
        *self
    }
}

impl<'a> PartialEq for dyn UnitKeyInterface + 'a {
    fn eq(&self, other: &Self) -> bool {
        self.as_key_ref() == other.as_key_ref()
    }
}

impl<'a> Eq for dyn UnitKeyInterface + 'a {}

impl<'a> Hash for dyn UnitKeyInterface + 'a {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_key_ref().hash(state);
    }
}

impl Hash for UnitKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_key_ref().hash(state);
    }
}

impl<'a> std::borrow::Borrow<dyn UnitKeyInterface + 'a> for UnitKey {
    fn borrow(&self) -> &(dyn UnitKeyInterface + 'a) {
        self
    }
}

impl<'a> UnitKeyRef<'a> {
    pub(super) fn new(level: UnitDBusLevel, primary: &'a str) -> Self {
        UnitKeyRef { level, primary }
    }

    pub(super) fn key_owned(self, flags: impl Into<FlagSet<UnitPropertiesFlags>>) -> UnitKey {
        UnitKey::new_string_flags(self.level, self.primary.to_owned(), flags)
    }
}

impl<'a> PartialEq<UnitKey> for UnitKeyRef<'a> {
    fn eq(&self, other: &UnitKey) -> bool {
        self.level == other.level && self.primary == other.unit_name
    }
}

impl<'a> PartialEq<UnitKeyRef<'a>> for UnitKey {
    fn eq(&self, other: &UnitKeyRef<'a>) -> bool {
        self.level == other.level && self.unit_name == other.primary
    }
}

#[derive(Debug, Clone)]
pub(super) struct TrackUnit {
    pub(super) unit: UnitInfo,
    position: u32,
}

impl TrackUnit {
    pub(super) fn new(unit: UnitInfo, position: u32) -> Self {
        Self { unit, position }
    }

    pub(super) fn position(&self) -> u32 {
        self.position
    }
}

#[derive(Debug, Clone, Default)]
pub(super) struct UnitTracker {
    map: HashMap<UnitKey, TrackUnit>,
}

impl UnitTracker {
    #[allow(clippy::mutable_key_type)]
    pub(super) fn with_capacity(capacity: usize) -> UnitTracker {
        let map = HashMap::with_capacity(capacity);
        Self { map }
    }

    // pub(crate) fn insert_unit(&mut self, unit: UnitInfo) -> Option<UnitInfo> {
    //     let key = UnitKey::new(&unit);
    //     self.insert(key, unit)
    // }

    pub(crate) fn insert(
        &mut self,
        key: UnitKey,
        unit: UnitInfo,
        position: u32,
    ) -> Option<TrackUnit> {
        self.map.insert(key, TrackUnit::new(unit, position))
    }

    pub(super) fn remove(&mut self, unit: &UnitInfo) -> Option<TrackUnit> {
        let key = UnitKey::new(unit);
        self.map.remove(&key)
    }

    pub(super) fn entry(
        &mut self,
        unit: &UnitInfo,
    ) -> std::collections::hash_map::Entry<'_, UnitKey, TrackUnit> {
        let key = UnitKey::new(unit);
        self.map.entry(key)
    }

    pub(super) fn get(&self, unit: &UnitInfo) -> Option<&TrackUnit> {
        let key = UnitKey::new(unit);
        self.get_from_key(&key)
    }

    pub(super) fn get_from_key(&self, key: &UnitKey) -> Option<&TrackUnit> {
        self.map.get(key)
    }

    pub(crate) fn contains_key(&self, key: &UnitKey) -> bool {
        self.map.contains_key(key)
    }

    pub(crate) fn get_key_value(
        &self,
        key: &dyn UnitKeyInterface,
    ) -> Option<(&UnitKey, &TrackUnit)> {
        self.map.get_key_value(key)
    }

    pub(super) fn iter(&self) -> std::collections::hash_map::Iter<'_, UnitKey, TrackUnit> {
        self.map.iter()
    }
}
