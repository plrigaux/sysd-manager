mod imp;
pub mod standard_output;

use crate::{
    common_methods_mod,
    widget::creator::{PageType, UnitCreatorWindow, unit_file_creator_page::UnitFileCreatorPage},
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
    pub fn new() -> Self {
        let obj: CreatorPageService = glib::Object::new();
        obj.set_tag(Some(PageType::Service.id()));
        obj
    }

    pub fn update_view(&self, page: &UnitFileCreatorPage) {
        self.imp().update_view(page);
    }

    pub fn update_from_unit_info(&self) {
        self.imp().update_from_unit_info();
    }
}

common_methods_mod!(CreatorPageService);

pub const ENVIRONMENT: &str = "Environment";
