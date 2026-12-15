mod imp;
pub mod standard_output;

use crate::widget::creator::{
    PageType, UnitCreatorWindow, unit_file_creator_page::UnitFileCreatorPage,
};
use adw::prelude::NavigationPageExt;
use base::enums::UnitDBusLevel;
use glib::{WeakRef, subclass::types::ObjectSubclassIsExt};
use gtk::glib::{self};

glib::wrapper! {

    pub struct CreatorPageService(ObjectSubclass<imp::CreatorPageServiceImp>)
    @extends adw::NavigationPage,  gtk::Widget,
    @implements gtk::Accessible,  gtk::Buildable,  gtk::ConstraintTarget ;
}

impl CreatorPageService {
    pub fn new(page: PageType) -> Self {
        let obj: CreatorPageService = glib::Object::new();
        obj.set_tag(Some(page.id()));
        obj
    }

    pub fn update_view(&self, page: &UnitFileCreatorPage) {
        self.imp().update_view(page);
    }

    pub fn update_from_file_content(&self, content: &str) {
        self.imp().update_from_file_content(content);
    }

    pub fn file_content(&self) -> String {
        self.imp().file_content()
    }

    pub fn update_from_unit_info(&self) {
        self.imp().update_from_unit_info();
    }

    pub fn advanced_mode(&self, advanced: bool) {
        self.imp().advanced_mode(advanced);
    }

    pub fn validate(&self) -> bool {
        self.imp().validate()
    }

    pub fn set_level(&self, level: UnitDBusLevel) {
        self.imp().set_level(level);
    }

    pub fn set_window(&self, window: WeakRef<UnitCreatorWindow>) {
        self.imp().set_window(window);
    }
}

pub const ENVIRONMENT: &str = "Environment";
