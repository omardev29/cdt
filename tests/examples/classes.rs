examples! {
    "classes/";
    property => ("9\n", ["struct CdtClass", "checked_add", ".f_points"]);
    polymorphic_view => ("4\n", ["enum CdtDyn", "match", "Option<CdtDyn"]);
}

pub(super) fn paths() -> &'static [&'static str] {
    FILES
}
