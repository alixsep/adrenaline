use slint_build::CompilerConfiguration;

/// The style only draws the scrollbars, which would follow a light desktop otherwise.
fn main() {
    let style = CompilerConfiguration::new().with_style("fluent-dark".into());
    slint_build::compile_with_config("app.slint", style).expect("the interface should compile");
}
