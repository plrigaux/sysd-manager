mod imp;

use adw::prelude::NavigationPageExt;
use glib::{WeakRef, subclass::types::ObjectSubclassIsExt};
use gtk::glib::{self};

use crate::widget::creator::{PageType, SaveUnit, UnitCreatorWindow};

glib::wrapper! {

    pub struct CreatorPageLaunch(ObjectSubclass<imp::LaunchCreatorPageImp>)
    @extends adw::NavigationPage,  gtk::Widget,
    @implements gtk::Accessible,  gtk::Buildable,  gtk::ConstraintTarget ;
}

impl CreatorPageLaunch {
    pub fn new() -> Self {
        let obj: CreatorPageLaunch = glib::Object::new();
        obj.set_tag(Some(PageType::Launch.id()));
        obj
    }

    // pub fn update_page(&self) {
    //     self.imp().update_page();
    // }

    pub fn handle_create_after(&self, msg: SaveUnit) {
        self.imp().handle_create_after(msg)
    }

    pub fn set_window(&self, window: WeakRef<UnitCreatorWindow>) {
        self.imp().set_window(window);
    }

    pub fn runtime(&self) -> bool {
        self.imp().runtime()
    }
}
