use base::enums::UnitDBusLevel;

glib::wrapper! {
    pub struct DBusLevelSelect(ObjectSubclass<imp::DBusLevelSelectImpl>);
}

impl DBusLevelSelect {
    fn new(key: &str, display: String) -> Self {
        let this_object: Self = glib::Object::new();
        this_object.set_key(key);
        this_object.set_label(display);
        this_object
    }

    pub fn list() -> Vec<DBusLevelSelect> {
        vec![
            DBusLevelSelect::new(
                UnitDBusLevel::System.as_str(),
                UnitDBusLevel::System.nice_label(),
            ),
            DBusLevelSelect::new(
                UnitDBusLevel::UserSession.as_str(),
                UnitDBusLevel::UserSession.nice_label(),
            ),
        ]
    }
}

mod imp {
    use glib::{
        self,
        object::ObjectExt,
        subclass::{object::*, types::ObjectSubclass},
    };
    use std::cell::RefCell;

    #[derive(Debug, glib::Properties, Default)]
    #[properties(wrapper_type = super::DBusLevelSelect)]
    pub struct DBusLevelSelectImpl {
        #[property(get, set)]
        pub key: RefCell<String>,

        #[property(get, set)]
        pub label: RefCell<String>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for DBusLevelSelectImpl {
        const NAME: &'static str = "DBusLevelSelect";
        type Type = super::DBusLevelSelect;
        type ParentType = glib::Object;
        fn new() -> Self {
            Default::default()
        }
    }

    #[glib::derived_properties]
    impl ObjectImpl for DBusLevelSelectImpl {}
}
