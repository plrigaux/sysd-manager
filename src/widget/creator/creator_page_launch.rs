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
    pub fn new(window: WeakRef<UnitCreatorWindow>, page: PageType) -> Self {
        let obj: CreatorPageLaunch = glib::Object::new();
        obj.imp().set_window(window);
        obj.set_tag(Some(page.id()));
        obj
    }

    pub fn update_page(&self) {
        self.imp().update_page();
    }

    pub fn handle_create_after(&self, msg: SaveUnit) {
        self.imp().handle_create_after(msg)
    }
}
