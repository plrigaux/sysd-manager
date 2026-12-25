use crate::{
    systemd::{
        data::UnitInfo,
        enums::{NumMatchType, StrMatchType},
    },
    widget::{
        unit_list::{UnitListPanel, column::SysdColumn, filter::BoolFilter},
        unit_properties_selector::save::{get_sysd_manager_config_dir, save_to_toml_file},
    },
};
use base::enums::UnitDBusLevel;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use std::{
    any::Any,
    borrow::Cow,
    cell::{Ref, RefCell},
    collections::HashSet,
    fmt::{self, Debug, Display},
    hash::Hash,
    rc::Rc,
    str::FromStr,
};
use systemd::enums::{ActiveState, LoadState, Preset, UnitFileStatus, UnitType};
use tokio::fs;
use tracing::{debug, error, info, warn};

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub enum UnitPropertyFilterType {
    Text,
    Element,
    NumU64,
    NumI32,
    NumU16,
    NumU32,
    NumI64,
    Bool,
}

impl UnitPropertyFilterType {
    fn as_str(&self) -> &str {
        match self {
            UnitPropertyFilterType::Text => "text",
            UnitPropertyFilterType::Element => "element",
            UnitPropertyFilterType::NumU64 => "u64",
            UnitPropertyFilterType::NumI32 => "i32",
            UnitPropertyFilterType::NumU16 => "u16",
            UnitPropertyFilterType::NumU32 => "u32",
            UnitPropertyFilterType::NumI64 => "i64",
            UnitPropertyFilterType::Bool => "bool",
        }
    }
}

impl Display for UnitPropertyFilterType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl TryFrom<String> for UnitPropertyFilterType {
    type Error = String;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        UnitPropertyFilterType::from_str(value.as_str())
    }
}

impl FromStr for UnitPropertyFilterType {
    type Err = String;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "bool" => Ok(UnitPropertyFilterType::Bool),
            "text" => Ok(UnitPropertyFilterType::Text),
            "element" => Ok(UnitPropertyFilterType::Element),
            "u64" => Ok(UnitPropertyFilterType::NumU64),
            "i32" => Ok(UnitPropertyFilterType::NumI32),
            "u16" => Ok(UnitPropertyFilterType::NumU16),
            "u32" => Ok(UnitPropertyFilterType::NumU32),
            "i64" => Ok(UnitPropertyFilterType::NumI64),
            err => Err(format!("Unkown Filter type {err:?}")),
        }
    }
}

pub trait UnitPropertyFilter: Debug {
    fn set_on_filter_apply_ui_func(&mut self, on_filter_apply_ui_func: Option<Box<dyn Fn(bool)>>);
    fn unset_on_filter_apply_ui_func(&mut self) {
        self.set_on_filter_apply_ui_func(None);
    }

    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
    fn ftype(&self) -> UnitPropertyFilterType;

    fn text(&self) -> Cow<'_, str> {
        Cow::from("")
    }

    fn match_type(&self) -> StrMatchType {
        StrMatchType::default()
    }

    fn num_match_type(&self) -> NumMatchType {
        NumMatchType::default()
    }

    fn unit_list_panel(&self) -> &UnitListPanel;

    fn id(&self) -> &String;

    fn clear_n_apply_filter(&mut self) {
        self.clear_filter();
        self.unit_list_panel().filter_assessor_change(
            self.id().as_str(),
            None,
            Some(gtk::FilterChange::LessStrict),
            true,
        );
    }

    fn clear_filter(&mut self);

    fn is_filter_applies(&self) -> bool;

    fn build_save_struct(&self) -> FilterSave;
}

pub fn get_filter_element<T>(prop_filter: &dyn UnitPropertyFilter) -> &FilterElement<T>
where
    T: Eq + Hash + Debug + 'static,
{
    match prop_filter.as_any().downcast_ref::<FilterElement<T>>() {
        Some(a) => a,
        None => {
            panic!("Type of prop_filter, Expect: FilterElement",);
        }
    }
    //.expect("downcast_mut to FilterElement")
}

pub fn get_filter_element_mut<T>(prop_filter: &mut dyn UnitPropertyFilter) -> &mut FilterElement<T>
where
    T: Eq + Hash + Debug + 'static,
{
    prop_filter
        .as_any_mut()
        .downcast_mut::<FilterElement<T>>()
        .expect("downcast_mut to FilterElement")
}

pub struct FilterElement<T>
where
    T: Eq + Hash + Debug,
{
    filter_elements: HashSet<T>,
    on_filter_apply_ui_func: Option<Box<dyn Fn(bool)>>,
    unit_property_getter_func: fn(&FilterElementAssessor<T>, &UnitInfo) -> bool,
    id: String,
    unit_list_panel: UnitListPanel,
    gen_type: &'static str,
}

impl<T> fmt::Debug for FilterElement<T>
where
    T: Eq + Hash + Debug + Clone + 'static,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let t = std::any::TypeId::of::<T>();

        f.debug_struct("FilterElement")
            .field("SUB_TYPE", &t)
            .field("filter_elements", &self.filter_elements)
            .field("id", &self.id)
            .finish()
    }
}

impl<T> FilterElement<T>
where
    T: Eq + Hash + Debug + Clone + 'static + ToString,
{
    pub fn new(
        id: &str,
        unit_property_getter_func: fn(&FilterElementAssessor<T>, &UnitInfo) -> bool,
        unit_list_panel: &UnitListPanel,
    ) -> Self {
        Self {
            filter_elements: Default::default(),
            on_filter_apply_ui_func: Default::default(),
            unit_property_getter_func,
            id: id.to_owned(),
            unit_list_panel: unit_list_panel.clone(),
            gen_type: std::any::type_name::<T>(),
        }
    }

    pub(crate) fn elements(&self) -> &HashSet<T> {
        &self.filter_elements
    }

    pub(crate) fn contains(&self, value: &T) -> bool {
        self.filter_elements.contains(value)
    }

    pub(crate) fn add_element(&mut self, f_element: T) {
        self.set_filter_elem(f_element, true);
    }

    pub(crate) fn remove_element(&mut self, f_element: T) {
        self.set_filter_elem(f_element, false);
    }

    pub(crate) fn set_filter_elem(&mut self, f_element: T, add_or_remove: bool) {
        let old_is_empty = self.filter_elements.is_empty();

        let has_changed = if add_or_remove {
            self.filter_elements.insert(f_element)
        } else {
            self.filter_elements.remove(&f_element)
        };

        let new_is_empty = self.filter_elements.is_empty();

        if old_is_empty != new_is_empty {
            self.on_filter_apply_ui(!new_is_empty);
        }

        let assessor: Option<Box<dyn UnitPropertyAssessor>> = if new_is_empty {
            None
        } else {
            Some(Box::new(FilterElementAssessor {
                filter_elements: self.filter_elements.clone(),
                filter_unit_func: self.unit_property_getter_func,
                id: self.id.clone(),
            }))
        };

        debug!("Filter Element has changed {}", has_changed);
        if !has_changed {
            return;
        }

        let change_type = match (add_or_remove, old_is_empty, new_is_empty) {
            (true, true, _) => Some(gtk::FilterChange::MoreStrict),
            (true, false, _) => Some(gtk::FilterChange::LessStrict),
            (false, _, false) => Some(gtk::FilterChange::MoreStrict),
            (false, _, true) => Some(gtk::FilterChange::LessStrict),
        };

        self.unit_list_panel
            .filter_assessor_change(&self.id, assessor, change_type, false);
    }

    fn on_filter_apply_ui(&self, filter_applies: bool) {
        if let Some(ref lambda) = self.on_filter_apply_ui_func {
            lambda(filter_applies)
        }
    }
}

impl<T> UnitPropertyFilter for FilterElement<T>
where
    T: Eq + Hash + Debug + Clone + 'static + ToString,
{
    fn set_on_filter_apply_ui_func(&mut self, lambda: Option<Box<dyn Fn(bool)>>) {
        self.on_filter_apply_ui_func = lambda
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn clear_n_apply_filter(&mut self) {
        self.filter_elements.clear();
        self.on_filter_apply_ui(false);
        self.unit_list_panel.filter_assessor_change(
            &self.id,
            None,
            Some(gtk::FilterChange::LessStrict),
            true,
        );
    }

    fn clear_filter(&mut self) {
        self.filter_elements.clear();
        self.on_filter_apply_ui(false);
    }

    fn is_filter_applies(&self) -> bool {
        !self.filter_elements.is_empty()
    }

    fn ftype(&self) -> UnitPropertyFilterType {
        UnitPropertyFilterType::Element
    }

    fn unit_list_panel(&self) -> &UnitListPanel {
        &self.unit_list_panel
    }

    fn id(&self) -> &String {
        &self.id
    }

    fn build_save_struct(&self) -> FilterSave {
        FilterSave {
            id: self.id().to_owned(),
            ftype: self.ftype().to_string(),
            elements: Some(self.elements().iter().map(|t| t.to_string()).collect()),
            text: None,
            match_type: None,
            element_type: Some(self.gen_type.to_owned()),
        }
    }
}

pub struct FilterText {
    filter_text: String,
    match_type: StrMatchType,
    case_insensitive: bool,
    filter_unset: bool,
    filter_invert: bool,
    on_filter_apply_ui_func: Option<Box<dyn Fn(bool)>>,
    filter_unit_func:
        fn(property_assessor: &FilterTextAssessor, unit: &UnitInfo, key: glib::Quark) -> bool,
    id: String,
    unit_list_panel: UnitListPanel,
    key: glib::Quark,
}

impl fmt::Debug for FilterText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FilterText")
            .field("filter_text", &self.filter_text)
            .field("id", &self.id)
            .finish()
    }
}

impl FilterText {
    pub fn new(
        id: &str,
        filter_unit_func: fn(
            property_assessor: &FilterTextAssessor,
            unit: &UnitInfo,
            key: glib::Quark,
        ) -> bool,
        unit_list_panel: &UnitListPanel,
        case_incensitive_default: bool,
    ) -> Self {
        Self::newq(
            id,
            filter_unit_func,
            unit_list_panel,
            case_incensitive_default,
            glib::Quark::from_str("default"),
        )
    }

    pub fn newq(
        id: &str,
        filter_unit_func: fn(
            property_assessor: &FilterTextAssessor,
            unit: &UnitInfo,
            key: glib::Quark,
        ) -> bool,
        unit_list_panel: &UnitListPanel,
        case_incensitive_default: bool,
        key: glib::Quark,
    ) -> Self {
        Self {
            filter_text: Default::default(),
            match_type: StrMatchType::default(),
            on_filter_apply_ui_func: Default::default(),
            filter_unit_func,
            id: id.to_owned(),
            unit_list_panel: unit_list_panel.clone(),
            key,
            filter_unset: false,
            filter_invert: false,
            case_insensitive: case_incensitive_default,
        }
    }

    pub fn set_filter_elem(&mut self, f_element: &str, update_widget: bool) {
        if f_element == self.filter_text {
            return;
        }

        let old_is_empty = self.filter_text.is_empty();
        let new_is_empty = f_element.is_empty();

        let change_type = if new_is_empty {
            gtk::FilterChange::LessStrict
        } else if f_element.len() > self.filter_text.len() && f_element.contains(&self.filter_text)
        {
            gtk::FilterChange::MoreStrict
        } else if f_element.len() < self.filter_text.len() && self.filter_text.contains(f_element) {
            gtk::FilterChange::LessStrict
        } else {
            gtk::FilterChange::Different
        };

        self.set_filter_text(f_element);

        let filter_applies = self.is_filter_applies();

        if old_is_empty != new_is_empty {
            self.on_filter_apply_ui(filter_applies);
        }

        let assessor: Option<Box<dyn UnitPropertyAssessor>> = if filter_applies {
            Some(Box::new(FilterTextAssessor::new(self)))
        } else {
            None
        };

        self.unit_list_panel.filter_assessor_change(
            &self.id,
            assessor,
            Some(change_type),
            update_widget,
        );
    }

    fn set_filter_text(&mut self, f_element: &str) {
        self.filter_text.replace_range(.., f_element);
    }

    pub fn set_filter_match_type(&mut self, match_type: StrMatchType, update_widget: bool) {
        debug!("Match type new {match_type:?} old {:?}", self.match_type);
        if match_type == self.match_type {
            debug!("exit same");
            return;
        }

        let change_type = match (match_type, self.match_type) {
            (StrMatchType::Contains, StrMatchType::StartWith) => gtk::FilterChange::LessStrict,
            (StrMatchType::Contains, StrMatchType::EndWith) => gtk::FilterChange::LessStrict,
            (StrMatchType::StartWith, StrMatchType::Contains) => gtk::FilterChange::MoreStrict,
            (StrMatchType::EndWith, StrMatchType::Contains) => gtk::FilterChange::MoreStrict,

            (_, _) => gtk::FilterChange::Different,
        };

        debug!("change_type {change_type:?}");

        self.match_type = match_type;

        if !self.is_filter_applies() {
            debug!("exit filter_text doesn't apply");
            return;
        }

        let assessor: Option<Box<dyn UnitPropertyAssessor>> =
            Some(Box::new(FilterTextAssessor::new(self)));

        self.unit_list_panel.filter_assessor_change(
            &self.id,
            assessor,
            Some(change_type),
            update_widget,
        );
    }

    pub fn set_filter_match_case_insensitive(
        &mut self,
        case_insensitive: bool,
        update_widget: bool,
    ) {
        let different = self.case_insensitive != case_insensitive;
        debug!(
            "set case insensitive old: {} new: {}",
            self.case_insensitive, case_insensitive
        );

        self.set_case_insensitive(case_insensitive);

        let filter_applies = self.is_filter_applies();

        if different {
            self.on_filter_apply_ui(filter_applies);
        }

        let assessor: Option<Box<dyn UnitPropertyAssessor>> = if filter_applies {
            Some(Box::new(FilterTextAssessor::new(self)))
        } else {
            None
        };

        let change_type = if case_insensitive {
            gtk::FilterChange::LessStrict
        } else {
            gtk::FilterChange::MoreStrict
        };

        self.unit_list_panel.filter_assessor_change(
            &self.id,
            assessor,
            Some(change_type),
            update_widget,
        );
    }

    fn set_case_insensitive(&mut self, case_insensitive: bool) {
        self.case_insensitive = case_insensitive;
    }

    pub(crate) fn set_filter_unset(&mut self, filter_unset: bool) {
        let different = self.filter_unset != filter_unset;

        self.filter_unset = filter_unset;

        let filter_applies = self.is_filter_applies();

        if different {
            self.on_filter_apply_ui(filter_applies);
        }

        let assessor: Option<Box<dyn UnitPropertyAssessor>> = if filter_applies {
            Some(Box::new(FilterTextAssessor::new(self)))
        } else {
            None
        };

        let change_type = gtk::FilterChange::Different;
        let update_widget = true;

        self.unit_list_panel.filter_assessor_change(
            &self.id,
            assessor,
            Some(change_type),
            update_widget,
        );
    }

    pub(crate) fn set_filter_invert(&mut self, filter_invert: bool) {
        let different = self.filter_invert != filter_invert;

        self.filter_invert = filter_invert;

        let filter_applies = self.is_filter_applies();

        if different {
            self.on_filter_apply_ui(filter_applies);
        }

        let assessor: Option<Box<dyn UnitPropertyAssessor>> = if filter_applies {
            Some(Box::new(FilterTextAssessor::new(self)))
        } else {
            None
        };

        let change_type = gtk::FilterChange::Different;

        let update_widget = true;
        self.unit_list_panel.filter_assessor_change(
            &self.id,
            assessor,
            Some(change_type),
            update_widget,
        );
    }

    pub(crate) fn is_case_insensitive(&self) -> bool {
        self.case_insensitive
    }

    pub(crate) fn is_invert(&self) -> bool {
        self.filter_invert
    }

    pub(crate) fn is_unset(&self) -> bool {
        self.filter_unset
    }

    fn on_filter_apply_ui(&self, filter_applies: bool) {
        if let Some(ref lambda) = self.on_filter_apply_ui_func {
            lambda(filter_applies)
        }
    }
}

impl UnitPropertyFilter for FilterText {
    fn set_on_filter_apply_ui_func(&mut self, lambda: Option<Box<dyn Fn(bool)>>) {
        self.on_filter_apply_ui_func = lambda
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn text(&self) -> Cow<'_, str> {
        Cow::from(&self.filter_text)
    }

    fn match_type(&self) -> StrMatchType {
        self.match_type
    }

    fn clear_filter(&mut self) {
        self.filter_text.clear();
        self.match_type = StrMatchType::default();
        self.filter_invert = false;
        self.filter_unset = false;

        self.on_filter_apply_ui(false);
    }

    fn is_filter_applies(&self) -> bool {
        !self.filter_text.is_empty() || self.filter_unset || self.filter_invert
    }

    fn ftype(&self) -> UnitPropertyFilterType {
        UnitPropertyFilterType::Text
    }

    fn unit_list_panel(&self) -> &UnitListPanel {
        &self.unit_list_panel
    }

    fn id(&self) -> &String {
        &self.id
    }

    fn build_save_struct(&self) -> FilterSave {
        FilterSave {
            id: self.id().to_owned(),
            ftype: self.ftype().to_string(),
            elements: None,
            text: Some(self.text().to_string()),
            match_type: Some(self.match_type.position()),
            element_type: None,
        }
    }
}

pub struct FilterNum<T>
where
    T: Debug,
{
    filter_num: Option<T>,
    match_type: NumMatchType,
    on_filter_apply_ui_func: Option<Box<dyn Fn(bool)>>,
    filter_unit_func: fn(&FilterNumAssessor<T>, &UnitInfo, glib::Quark) -> bool,
    id: String,
    unit_list_panel: UnitListPanel,
    key: glib::Quark,
    ftype: UnitPropertyFilterType,
}

impl<T> fmt::Debug for FilterNum<T>
where
    T: Debug,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FilterNum")
            .field("filter_num", &self.filter_num)
            .field("id", &self.id)
            .finish()
    }
}

impl<T> FilterNum<T>
where
    T: Debug + Default + PartialEq + PartialOrd + Copy + ToString + 'static,
{
    pub fn new(
        id: &str,
        filter_unit_func: fn(&FilterNumAssessor<T>, &UnitInfo, glib::Quark) -> bool,
        unit_list_panel: &UnitListPanel,
        key: glib::Quark,
        ftype: UnitPropertyFilterType,
    ) -> Self {
        Self {
            filter_num: Default::default(),
            match_type: NumMatchType::default(),
            on_filter_apply_ui_func: Default::default(),
            filter_unit_func,
            id: id.to_string(),
            unit_list_panel: unit_list_panel.clone(),
            key,
            ftype,
        }
    }

    pub fn set_filter_elem(&mut self, f_element: Option<T>, update_widget: bool) {
        if f_element == self.filter_num {
            return;
        }

        let new_is_none = f_element.is_none();
        let filter_applies = !new_is_none;
        let old_is_none = self.filter_num.is_none();

        let change_type = if new_is_none {
            gtk::FilterChange::LessStrict
        } else {
            gtk::FilterChange::Different
        };

        self.set_num(f_element);

        if old_is_none != new_is_none {
            self.on_filter_apply_ui(filter_applies);
        }

        let assessor: Option<Box<dyn UnitPropertyAssessor>> = if filter_applies {
            Some(Box::new(FilterNumAssessor::new(self)))
        } else {
            None
        };

        self.unit_list_panel.filter_assessor_change(
            &self.id,
            assessor,
            Some(change_type),
            update_widget,
        );
    }

    fn set_num(&mut self, value: Option<T>) {
        self.filter_num = value
    }

    pub fn set_filter_match_type(&mut self, match_type: NumMatchType, update_widget: bool) {
        debug!("Match type new {match_type:?} old {:?}", self.match_type);
        if match_type == self.match_type {
            debug!("exit same");
            return;
        }

        let change_type = match (self.match_type, match_type) {
            (NumMatchType::Equals, NumMatchType::GreaterEquals) => gtk::FilterChange::LessStrict,
            (NumMatchType::Equals, NumMatchType::SmallerEquals) => gtk::FilterChange::LessStrict,
            (NumMatchType::SmallerEquals, NumMatchType::Smaller) => gtk::FilterChange::MoreStrict,
            (NumMatchType::GreaterEquals, NumMatchType::Greater) => gtk::FilterChange::MoreStrict,
            (NumMatchType::Smaller, NumMatchType::SmallerEquals) => gtk::FilterChange::LessStrict,
            (NumMatchType::Greater, NumMatchType::GreaterEquals) => gtk::FilterChange::LessStrict,
            (_, _) => gtk::FilterChange::Different,
        };

        debug!("change_type {change_type:?}");

        self.match_type = match_type;

        //FIXME self.filter_text.is_empty()

        /*         if self.filter_text.is_empty() {
            debug!("exit filter_text empty");
            return;
        } */

        let assessor: Option<Box<dyn UnitPropertyAssessor>> =
            Some(Box::new(FilterNumAssessor::new(self)));

        self.unit_list_panel.filter_assessor_change(
            &self.id,
            assessor,
            Some(change_type),
            update_widget,
        );
    }

    fn on_filter_apply_ui(&self, filter_applies: bool) {
        if let Some(ref lambda) = self.on_filter_apply_ui_func {
            lambda(filter_applies)
        }
    }
}

impl<T> UnitPropertyFilter for FilterNum<T>
where
    T: Debug + Default + PartialEq + PartialOrd + Copy + ToString + 'static,
{
    fn set_on_filter_apply_ui_func(&mut self, on_filter_apply_ui_func: Option<Box<dyn Fn(bool)>>) {
        self.on_filter_apply_ui_func = on_filter_apply_ui_func
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn text(&self) -> Cow<'_, str> {
        match &self.filter_num {
            Some(val) => {
                let s = val.to_string();
                Cow::from(s)
            }
            None => Cow::from(""),
        }
    }

    fn match_type(&self) -> StrMatchType {
        StrMatchType::default()
    }

    fn num_match_type(&self) -> NumMatchType {
        self.match_type
    }

    fn clear_filter(&mut self) {
        self.match_type = NumMatchType::default();

        self.on_filter_apply_ui(false);
    }

    fn is_filter_applies(&self) -> bool {
        self.filter_num.is_some()
    }

    fn ftype(&self) -> UnitPropertyFilterType {
        self.ftype
    }

    fn unit_list_panel(&self) -> &UnitListPanel {
        &self.unit_list_panel
    }

    fn id(&self) -> &String {
        &self.id
    }

    fn build_save_struct(&self) -> FilterSave {
        FilterSave {
            id: self.id().to_owned(),
            ftype: self.ftype().to_string(),
            elements: None,
            text: Some(self.text().to_string()),
            match_type: None,
            element_type: None,
        }
    }
}

pub trait UnitPropertyAssessor: Debug {
    fn filter_unit(&self, unit: &UnitInfo) -> bool;
    fn id(&self) -> &str;
    fn text(&self) -> &str {
        ""
    }

    fn match_type(&self) -> StrMatchType {
        StrMatchType::default()
    }

    // fn to_write(&self) ->
}

pub struct FilterBool {
    filter_bool: Option<BoolFilter>,
    on_filter_apply_ui_func: Option<Box<dyn Fn(bool)>>,
    filter_unit_func: fn(&FilterBoolAssessor, &UnitInfo, glib::Quark) -> bool,
    id: String,
    unit_list_panel: UnitListPanel,
    key: glib::Quark,
}

impl Debug for FilterBool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FilterNum")
            .field("filter_bool", &self.filter_bool)
            .field("id", &self.id)
            .finish()
    }
}

impl FilterBool {
    pub fn new(
        id: &str,
        filter_unit_func: fn(&FilterBoolAssessor, &UnitInfo, glib::Quark) -> bool,
        unit_list_panel: &UnitListPanel,
        key: glib::Quark,
    ) -> Self {
        Self {
            filter_bool: Default::default(),
            on_filter_apply_ui_func: Default::default(),
            filter_unit_func,
            id: id.to_string(),
            unit_list_panel: unit_list_panel.clone(),
            key,
        }
    }

    pub fn set_filter_elem(&mut self, f_element: Option<BoolFilter>) {
        if f_element == self.filter_bool {
            return;
        }

        let new_is_none = f_element.is_none();
        let filter_applies = !new_is_none;
        let old_is_none = self.filter_bool.is_none();

        let change_type = gtk::FilterChange::Different;

        self.set_filter_value(f_element);

        if old_is_none != new_is_none {
            self.on_filter_apply_ui(filter_applies);
        }

        let assessor: Option<Box<dyn UnitPropertyAssessor>> = if filter_applies {
            Some(Box::new(FilterBoolAssessor::new(self)))
        } else {
            None
        };

        self.unit_list_panel.filter_assessor_change(
            &self.id,
            assessor,
            Some(change_type),
            true, //TODO check cases
        );
    }

    pub fn filter_value(&self) -> Option<BoolFilter> {
        self.filter_bool
    }

    pub fn set_filter_value(&mut self, value: Option<BoolFilter>) {
        self.filter_bool = value
    }

    fn on_filter_apply_ui(&self, filter_applies: bool) {
        if let Some(ref lambda) = self.on_filter_apply_ui_func {
            lambda(filter_applies)
        }
    }
}

impl UnitPropertyFilter for FilterBool {
    fn set_on_filter_apply_ui_func(&mut self, lambda: Option<Box<dyn Fn(bool)>>) {
        self.on_filter_apply_ui_func = lambda
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn text(&self) -> Cow<'_, str> {
        match &self.filter_bool {
            Some(val) => {
                let s = val.code();
                Cow::from(s)
            }
            None => Cow::from(""),
        }
    }

    fn match_type(&self) -> StrMatchType {
        StrMatchType::default()
    }

    fn clear_filter(&mut self) {
        self.filter_bool = Default::default();
        self.on_filter_apply_ui(false);
    }

    fn is_filter_applies(&self) -> bool {
        self.filter_bool.is_some()
    }

    fn ftype(&self) -> UnitPropertyFilterType {
        UnitPropertyFilterType::Bool
    }

    fn unit_list_panel(&self) -> &UnitListPanel {
        &self.unit_list_panel
    }

    fn id(&self) -> &String {
        &self.id
    }

    fn build_save_struct(&self) -> FilterSave {
        FilterSave {
            id: self.id().to_owned(),
            ftype: self.ftype().to_string(),
            elements: None,
            text: self.filter_bool.map(|b| b.code().to_owned()),
            match_type: None,
            element_type: None,
        }
    }
}

#[derive(Debug)]
pub struct FilterElementAssessor<T>
where
    T: Eq + Hash + Debug,
{
    filter_elements: HashSet<T>,
    filter_unit_func: fn(&FilterElementAssessor<T>, &UnitInfo) -> bool,
    id: String,
}

impl<T> FilterElementAssessor<T>
where
    T: Eq + Hash + Debug,
{
    pub(crate) fn filter_unit_value(&self, unit_value: &T) -> bool {
        self.filter_elements.contains(unit_value)
    }
}

impl<T> UnitPropertyAssessor for FilterElementAssessor<T>
where
    T: Eq + Hash + Debug,
{
    fn filter_unit(&self, unit: &UnitInfo) -> bool {
        (self.filter_unit_func)(self, unit)
    }

    fn id(&self) -> &str {
        &self.id
    }
}

#[derive(Debug)]
pub struct FilterTextAssessor {
    filter_text: String,
    filter_unit_func: fn(&FilterTextAssessor, &UnitInfo, glib::Quark) -> bool,
    id: String,
    key: glib::Quark,
    pub(crate) filter_unit_value_func:
        fn(filter_text: &FilterTextAssessor, unit_value: Option<&String>) -> bool,
}

impl FilterTextAssessor {
    fn new(filter_text: &FilterText) -> Self {
        let filter_unit_value_func = if filter_text.filter_unset {
            if filter_text.filter_invert {
                Self::filter_unit_value_func_unset_inv
            } else {
                Self::filter_unit_value_func_unset
            }
        } else {
            match (
                filter_text.match_type,
                filter_text.filter_invert,
                filter_text.case_insensitive,
            ) {
                (StrMatchType::Contains, false, false) => Self::filter_unit_value_func_contains,
                (StrMatchType::Contains, false, true) => {
                    Self::filter_unit_value_func_contains_case_insensitive
                }
                (StrMatchType::Contains, true, false) => {
                    Self::filter_unit_value_func_contains_inv_case_insensitive
                }
                (StrMatchType::Contains, true, true) => Self::filter_unit_value_func_contains_inv,
                (StrMatchType::StartWith, false, false) => Self::filter_unit_value_func_start_with,
                (StrMatchType::StartWith, false, true) => {
                    Self::filter_unit_value_func_start_with_insensitive
                }
                (StrMatchType::StartWith, true, false) => {
                    Self::filter_unit_value_func_start_with_inv
                }
                (StrMatchType::StartWith, true, true) => {
                    Self::filter_unit_value_func_start_with_inv_insensitive
                }
                (StrMatchType::EndWith, false, false) => Self::filter_unit_value_func_end_with,
                (StrMatchType::EndWith, false, true) => {
                    Self::filter_unit_value_func_end_with_insensitive
                }
                (StrMatchType::EndWith, true, false) => Self::filter_unit_value_func_end_with_inv,
                (StrMatchType::EndWith, true, true) => {
                    Self::filter_unit_value_func_end_with_inv_insensitive
                }
                (StrMatchType::Equals, false, false) => Self::filter_unit_value_func_equals,
                (StrMatchType::Equals, false, true) => {
                    Self::filter_unit_value_func_equals_insensitive
                }
                (StrMatchType::Equals, true, false) => Self::filter_unit_value_func_equals_inv,
                (StrMatchType::Equals, true, true) => {
                    Self::filter_unit_value_func_equals_inv_insensitive
                }
            }
        };

        FilterTextAssessor {
            filter_text: if filter_text.case_insensitive {
                filter_text.filter_text.to_ascii_lowercase()
            } else {
                filter_text.filter_text.clone()
            },
            filter_unit_func: filter_text.filter_unit_func,
            id: filter_text.id.clone(),
            filter_unit_value_func,
            key: filter_text.key,
        }
    }

    fn filter_unit_value_func_unset(&self, unit_value: Option<&String>) -> bool {
        unit_value.is_none()
    }

    fn filter_unit_value_func_unset_inv(&self, unit_value: Option<&String>) -> bool {
        unit_value.is_some()
    }

    fn filter_unit_value_func_contains_inv(&self, unit_value: Option<&String>) -> bool {
        !self.filter_unit_value_func_contains(unit_value)
    }

    fn filter_unit_value_func_contains_inv_case_insensitive(
        &self,
        unit_value: Option<&String>,
    ) -> bool {
        !self.filter_unit_value_func_contains_case_insensitive(unit_value)
    }

    fn filter_unit_value_func_contains(&self, unit_value: Option<&String>) -> bool {
        if let Some(unit_value) = unit_value {
            unit_value.contains(&self.filter_text)
        } else {
            false
        }
    }

    fn filter_unit_value_func_contains_case_insensitive(
        &self,
        unit_value: Option<&String>,
    ) -> bool {
        if let Some(unit_value) = unit_value {
            unit_value.to_ascii_lowercase().contains(&self.filter_text)
        } else {
            false
        }
    }

    fn filter_unit_value_func_start_with_inv(&self, unit_value: Option<&String>) -> bool {
        !self.filter_unit_value_func_start_with(unit_value)
    }

    fn filter_unit_value_func_start_with_inv_insensitive(
        &self,
        unit_value: Option<&String>,
    ) -> bool {
        !self.filter_unit_value_func_start_with_insensitive(unit_value)
    }

    fn filter_unit_value_func_start_with(&self, unit_value: Option<&String>) -> bool {
        if let Some(unit_value) = unit_value {
            unit_value.starts_with(&self.filter_text)
        } else {
            false
        }
    }

    fn filter_unit_value_func_start_with_insensitive(&self, unit_value: Option<&String>) -> bool {
        if let Some(unit_value) = unit_value {
            unit_value
                .to_ascii_lowercase()
                .starts_with(&self.filter_text)
        } else {
            false
        }
    }

    fn filter_unit_value_func_end_with_inv(&self, unit_value: Option<&String>) -> bool {
        !self.filter_unit_value_func_end_with(unit_value)
    }

    fn filter_unit_value_func_end_with_inv_insensitive(&self, unit_value: Option<&String>) -> bool {
        !self.filter_unit_value_func_end_with_insensitive(unit_value)
    }

    fn filter_unit_value_func_end_with(&self, unit_value: Option<&String>) -> bool {
        if let Some(unit_value) = unit_value {
            unit_value.ends_with(&self.filter_text)
        } else {
            false
        }
    }

    fn filter_unit_value_func_end_with_insensitive(&self, unit_value: Option<&String>) -> bool {
        if let Some(unit_value) = unit_value {
            unit_value.to_ascii_lowercase().ends_with(&self.filter_text)
        } else {
            false
        }
    }

    fn filter_unit_value_func_equals_inv(&self, unit_value: Option<&String>) -> bool {
        if let Some(unit_value) = unit_value {
            unit_value.ne(&self.filter_text)
        } else {
            true
        }
    }

    fn filter_unit_value_func_equals_inv_insensitive(&self, unit_value: Option<&String>) -> bool {
        if let Some(unit_value) = unit_value {
            unit_value.to_ascii_lowercase().ne(&self.filter_text)
        } else {
            true
        }
    }

    fn filter_unit_value_func_equals(&self, unit_value: Option<&String>) -> bool {
        if let Some(unit_value) = unit_value {
            unit_value.eq(&self.filter_text)
        } else {
            false
        }
    }

    fn filter_unit_value_func_equals_insensitive(&self, unit_value: Option<&String>) -> bool {
        if let Some(unit_value) = unit_value {
            unit_value.to_ascii_lowercase().eq(&self.filter_text)
        } else {
            false
        }
    }
}

impl UnitPropertyAssessor for FilterTextAssessor {
    fn filter_unit(&self, unit: &UnitInfo) -> bool {
        (self.filter_unit_func)(self, unit, self.key)
    }

    fn id(&self) -> &str {
        &self.id
    }

    fn text(&self) -> &str {
        &self.filter_text
    }
}
pub struct FilterNumAssessor<T>
where
    T: Debug,
{
    filter_num: Option<T>,
    //match_type: MatchType, //TODO make distintive struct to avoid runtime if
    filter_unit_func: fn(&FilterNumAssessor<T>, &UnitInfo, glib::Quark) -> bool,
    id: String,
    pub(crate) filter_unit_value_func:
        fn(filter_text: &FilterNumAssessor<T>, unit_value: Option<T>) -> bool,
    key: glib::Quark,
}

impl<T> Debug for FilterNumAssessor<T>
where
    T: Debug,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FilterNumAssessor")
            .field("id", &self.id)
            .field("key", &self.key)
            .field("filter_num", &self.filter_num)
            .finish()
    }
}

impl<T> FilterNumAssessor<T>
where
    T: Debug + Copy + PartialEq + PartialOrd,
{
    fn new(filter_num: &FilterNum<T>) -> Self {
        let filter_unit_value_func = match (filter_num.filter_num, filter_num.match_type) {
            (None, _) => Self::filter_unit_value_func_empty,

            (Some(_), NumMatchType::Equals) => Self::filter_unit_value_func_equals,
            (Some(_), NumMatchType::Greater) => Self::filter_unit_value_func_greater,
            (Some(_), NumMatchType::Smaller) => Self::filter_unit_value_func_smaller,
            (Some(_), NumMatchType::GreaterEquals) => Self::filter_unit_value_func_greater_equals,
            (Some(_), NumMatchType::SmallerEquals) => Self::filter_unit_value_func_smaller_equals,
        };

        Self {
            filter_num: filter_num.filter_num,
            filter_unit_func: filter_num.filter_unit_func,
            id: filter_num.id.clone(),
            filter_unit_value_func,
            key: filter_num.key,
        }
    }

    fn filter_unit_value_func_empty(&self, _unit_value: Option<T>) -> bool {
        true
    }

    fn filter_unit_value_func_equals(&self, unit_value: Option<T>) -> bool {
        unit_value == self.filter_num
    }

    fn filter_unit_value_func_smaller(&self, unit_value: Option<T>) -> bool {
        unit_value < self.filter_num
    }

    fn filter_unit_value_func_smaller_equals(&self, unit_value: Option<T>) -> bool {
        unit_value <= self.filter_num
    }

    fn filter_unit_value_func_greater(&self, unit_value: Option<T>) -> bool {
        unit_value > self.filter_num
    }

    fn filter_unit_value_func_greater_equals(&self, unit_value: Option<T>) -> bool {
        unit_value >= self.filter_num
    }
}

impl<T> UnitPropertyAssessor for FilterNumAssessor<T>
where
    T: Debug,
{
    fn filter_unit(&self, unit: &UnitInfo) -> bool {
        (self.filter_unit_func)(self, unit, self.key)
    }

    fn id(&self) -> &str {
        &self.id
    }

    fn text(&self) -> &str {
        ""
    }
}

pub struct FilterBoolAssessor {
    //match_type: MatchType, //TODO make distintive struct to avoid runtime if
    filter_unit_func: fn(&FilterBoolAssessor, &UnitInfo, glib::Quark) -> bool,
    id: String,
    pub(crate) filter_unit_value_func:
        fn(filter_text: &FilterBoolAssessor, unit_value: Option<bool>) -> bool,
    key: glib::Quark,
}

impl Debug for FilterBoolAssessor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FilterBoolAssessor")
            .field("id", &self.id)
            .field("key", &self.key)
            .finish()
        //The comparator is in the function pointer
    }
}

impl FilterBoolAssessor {
    fn new(filter_bool: &FilterBool) -> Self {
        let filter_unit_value_func = match filter_bool.filter_bool {
            Some(BoolFilter::True) => Self::compare_true,
            Some(BoolFilter::False) => Self::compare_false,
            Some(BoolFilter::Set) => Self::is_set,
            Some(BoolFilter::Unset) => Self::is_not_set,
            None => Self::empty,
        };

        Self {
            filter_unit_func: filter_bool.filter_unit_func,
            id: filter_bool.id.clone(),
            filter_unit_value_func,
            key: filter_bool.key,
        }
    }

    fn empty(&self, _unit_value: Option<bool>) -> bool {
        true
    }

    fn is_set(&self, unit_value: Option<bool>) -> bool {
        unit_value.is_some()
    }

    fn is_not_set(&self, unit_value: Option<bool>) -> bool {
        unit_value.is_none()
    }

    fn compare_true(&self, unit_value: Option<bool>) -> bool {
        Some(true) == unit_value
    }

    fn compare_false(&self, unit_value: Option<bool>) -> bool {
        Some(false) == unit_value
    }
}

impl UnitPropertyAssessor for FilterBoolAssessor {
    fn filter_unit(&self, unit: &UnitInfo) -> bool {
        (self.filter_unit_func)(self, unit, self.key)
    }

    fn id(&self) -> &str {
        &self.id
    }

    fn text(&self) -> &str {
        ""
    }
}

#[derive(Serialize, Deserialize, Debug)]
pub struct FilterListSave {
    #[serde(rename = "filter")]
    pub filters: Vec<FilterSave>,
}

#[derive(Serialize, Deserialize, Debug, Default)]
#[serde(default)]
pub struct FilterSave {
    id: String,
    ftype: String,
    elements: Option<Vec<String>>,
    text: Option<String>,
    match_type: Option<u32>,
    element_type: Option<String>,
}

type FilterType<'a> = Ref<'a, IndexMap<String, Rc<RefCell<Box<dyn UnitPropertyFilter + 'static>>>>>;

pub fn save_filter<'a>(filters: FilterType<'a>) {
    let filters: Vec<_> = filters
        .values()
        .filter(|pf| pf.borrow().is_filter_applies())
        .map(|pf| pf.borrow().build_save_struct())
        .collect();

    systemd::runtime().spawn(save_filters_async(filters));
}

const FILTERS_FILE_NAME: &str = "filters.toml";

async fn save_filters_async(filters: Vec<FilterSave>) {
    let flist = FilterListSave { filters };
    let sysd_manager_config_dir = get_sysd_manager_config_dir();
    if let Err(e) = fs::create_dir_all(&sysd_manager_config_dir).await {
        error!(
            "Failed to create config directory {:?}: {}",
            sysd_manager_config_dir, e
        );
        return;
    }
    let config_path = sysd_manager_config_dir.join(FILTERS_FILE_NAME);

    if let Err(e) = save_to_toml_file(&flist, &config_path).await {
        error!(
            "Failed to save filters to TOML file: {:?} {:?}",
            config_path, e
        );
    } else {
        info!("Filters saved to {:?}", config_path);
    }
}

const TUNIT_NAME: &str = "sysd_manager_comcontroler::enums::UnitType";
const TDBUS_LEVEL: &str = "sysd_manager_base::enums::UnitDBusLevel";
const TUNIT_FILE_STATUS: &str = "sysd_manager_comcontroler::enums::UnitFileStatus";
const TPRESET: &str = "sysd_manager_comcontroler::enums::Preset";
const TLOADSTATE: &str = "sysd_manager_comcontroler::enums::LoadState";
const TACTIVESTATE: &str = "sysd_manager_comcontroler::enums::ActiveState";
const TSTRING: &str = "alloc::string::String";

macro_rules! fill_filter_num {
    ($text:expr, $ftype:expr, $filter_mut:expr, $typ:ty) => {
        if let Some(num_filter) = $filter_mut.as_any_mut().downcast_mut::<FilterNum<$typ>>()
            && let Some(value) = $text
        {
            if let Ok(value) = value.parse::<$typ>() {
                num_filter.set_filter_elem(Some(value), true);
            }
        } else {
            warn!("Some Error {:?}", $ftype);
            continue;
        }
    };
}

macro_rules! fill_filter_element {
    ($elements:expr, $ftype:expr, $filter_mut:expr, $typ:ty ) => {
        if let Some(elem_filter) = $filter_mut
            .as_any_mut()
            .downcast_mut::<FilterElement<$typ>>()
        {
            if let Some(values) = $elements {
                for value in values {
                    let value: $typ = value.into();
                    elem_filter.set_filter_elem(value, true);
                }
            } else {
                warn!("Some Error {:?}", $ftype);
                continue;
            }
        } else {
            error!("Filter bad cast {:?}", $ftype);
            continue;
        }
    };
}

pub(crate) fn load_filters(
    unit_list_panel: &UnitListPanel,
) -> IndexMap<String, Rc<RefCell<Box<dyn UnitPropertyFilter + 'static>>>> {
    let map = IndexMap::new();
    let Some(saved_filters) = load_filters_base() else {
        return map;
    };

    let mut map = IndexMap::new();
    for saved_filter in saved_filters.filters {
        let id: SysdColumn = saved_filter.id.into();
        let Some(filter) = unit_list_panel.lazy_get_filter_property(&id) else {
            warn!("No filter ???");
            continue;
        };

        let ftype: Result<UnitPropertyFilterType, String> =
            UnitPropertyFilterType::from_str(saved_filter.ftype.as_str());
        let Ok(ftype) = ftype.inspect_err(|str_err| warn!("Error {str_err}")) else {
            continue;
        };

        let mut filter_mut = filter.borrow_mut();

        if filter_mut.ftype() != ftype {
            warn!("Filter not match {:?} {:?}", ftype, filter_mut.ftype());
            continue;
        }

        match ftype {
            UnitPropertyFilterType::Text => {
                if let Some(text_filter) = filter_mut.as_any_mut().downcast_mut::<FilterText>()
                    && let Some(value) = saved_filter.text
                {
                    text_filter.set_filter_elem(&value, true);

                    if let Some(match_type) = saved_filter.match_type {
                        let match_type = match_type.into();
                        text_filter.set_filter_match_type(match_type, false);
                    }
                } else {
                    warn!("Some Error {:?}", ftype);
                    continue;
                }
            }
            UnitPropertyFilterType::Element => {
                let Some(element_type) = saved_filter.element_type else {
                    warn!("No element type");
                    continue;
                };

                match element_type.as_str() {
                    TUNIT_NAME => {
                        fill_filter_element!(saved_filter.elements, ftype, filter_mut, UnitType)
                    }
                    TDBUS_LEVEL => {
                        fill_filter_element!(
                            saved_filter.elements,
                            ftype,
                            filter_mut,
                            UnitDBusLevel
                        )
                    }
                    TUNIT_FILE_STATUS => {
                        fill_filter_element!(
                            saved_filter.elements,
                            ftype,
                            filter_mut,
                            UnitFileStatus
                        )
                    }
                    TPRESET => {
                        fill_filter_element!(saved_filter.elements, ftype, filter_mut, Preset)
                    }
                    TLOADSTATE => {
                        fill_filter_element!(saved_filter.elements, ftype, filter_mut, LoadState)
                    }
                    TACTIVESTATE => {
                        fill_filter_element!(saved_filter.elements, ftype, filter_mut, ActiveState)
                    }
                    TSTRING => {
                        fill_filter_element!(saved_filter.elements, ftype, filter_mut, String)
                    }

                    _ => {
                        error!("unit type not handeled {:?}", element_type);
                        continue;
                    }
                }
            }
            UnitPropertyFilterType::NumU64 => {
                fill_filter_num!(saved_filter.text, ftype, filter_mut, u64)
            }
            UnitPropertyFilterType::NumI64 => {
                fill_filter_num!(saved_filter.text, ftype, filter_mut, i64)
            }
            UnitPropertyFilterType::NumI32 => {
                fill_filter_num!(saved_filter.text, ftype, filter_mut, i32)
            }
            UnitPropertyFilterType::NumU32 => {
                fill_filter_num!(saved_filter.text, ftype, filter_mut, u32)
            }
            UnitPropertyFilterType::NumU16 => {
                fill_filter_num!(saved_filter.text, ftype, filter_mut, u16)
            }
            UnitPropertyFilterType::Bool => {
                if let Some(bool_filter) = filter_mut.as_any_mut().downcast_mut::<FilterBool>() {
                    bool_filter.set_filter_elem(saved_filter.text.map(|s| s.into()));
                } else {
                    warn!("Some Error {:?}", ftype);
                }
            }
        };

        drop(filter_mut);

        let id = filter.borrow().id().clone();
        map.insert(id, filter);
    }
    map
}

fn load_filters_base() -> Option<FilterListSave> {
    systemd::runtime().block_on(load_filters_async())
}

pub(crate) async fn load_filters_async() -> Option<FilterListSave> {
    let sysd_manager_config_dir = get_sysd_manager_config_dir();

    if !sysd_manager_config_dir.exists() {
        info!(
            "Config directory {:?} does not exist. Using default configuration.",
            sysd_manager_config_dir
        );
        return None;
    }

    let config_path = sysd_manager_config_dir.join(FILTERS_FILE_NAME);

    if !config_path.exists() {
        info!(
            "Config file {:?} does not exist. Using default configuration.",
            config_path
        );
        return None;
    }

    match fs::read_to_string(&config_path).await {
        Ok(toml_str) => match toml::from_str::<FilterListSave>(&toml_str) {
            Ok(config) => {
                if config.filters.is_empty() {
                    warn!("Loaded config is empty, FALLBACK on default");
                    None
                } else {
                    Some(config)
                }
            }
            Err(e) => {
                error!("Failed to parse TOML from {:?}: {}", config_path, e);
                None
            }
        },
        Err(e) => {
            error!("Failed to read config file {:?}: {}", config_path, e);
            None
        }
    }
}

#[cfg(test)]
mod test {
    use std::any::type_name;

    use super::*;

    #[test]
    fn test_comp() {
        let a = 4;
        let b = None;

        let c = Some(a) < b;

        println!("c {c}");

        let d = Some(a) > b;

        println!("d {d}");
    }

    #[test]
    fn test_element_type_string() {
        let v = vec![
            (TUNIT_NAME, type_name::<UnitType>()),
            (TDBUS_LEVEL, type_name::<UnitDBusLevel>()),
            (TUNIT_FILE_STATUS, type_name::<UnitFileStatus>()),
            (TPRESET, type_name::<Preset>()),
            (TLOADSTATE, type_name::<LoadState>()),
            (TACTIVESTATE, type_name::<ActiveState>()),
            (TSTRING, type_name::<String>()),
        ];

        for (a, b) in v {
            assert_eq!(a, b)
        }
    }
}
