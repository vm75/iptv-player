fn main() {
    slint_build::compile("ui/app.slint").expect("compile Slint UI");
    cfg_aliases::cfg_aliases! {
        slint_gstreamer_egl: { target_os = "linux" },
    }
}
