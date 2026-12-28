//! Names the language of a file by its path.

use std::path::Path;

const OTHER: &str = "Other";

pub fn language_of(path: &Path) -> &'static str {
    let name = path.file_name().and_then(|name| name.to_str()).unwrap_or("");
    match name {
        "Makefile" | "makefile" | "GNUmakefile" => return "Makefile",
        "Dockerfile" | "Containerfile" => return "Dockerfile",
        "CMakeLists.txt" => return "CMake",
        "Gemfile" | "Rakefile" | "Podfile" => return "Ruby",
        _ => {}
    }
    let extension = path.extension().and_then(|extension| extension.to_str()).unwrap_or("");
    match extension.to_ascii_lowercase().as_str() {
        "rs" => "Rust",
        "py" | "pyi" => "Python",
        "ipynb" => "Jupyter",
        "js" | "jsx" | "mjs" | "cjs" => "JavaScript",
        "ts" | "tsx" | "mts" | "cts" => "TypeScript",
        "html" | "htm" => "HTML",
        "css" => "CSS",
        "scss" | "sass" | "less" => "Sass/Less",
        "vue" => "Vue",
        "svelte" => "Svelte",
        "astro" => "Astro",
        "go" => "Go",
        "c" | "h" => "C",
        "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" => "C++",
        "cs" => "C#",
        "java" => "Java",
        "kt" | "kts" => "Kotlin",
        "swift" => "Swift",
        "m" | "mm" => "Objective-C",
        "rb" => "Ruby",
        "php" => "PHP",
        "dart" => "Dart",
        "lua" => "Lua",
        "r" => "R",
        "jl" => "Julia",
        "scala" => "Scala",
        "clj" | "cljs" => "Clojure",
        "ex" | "exs" => "Elixir",
        "erl" => "Erlang",
        "hs" => "Haskell",
        "ml" | "mli" => "OCaml",
        "fs" | "fsx" => "F#",
        "zig" => "Zig",
        "nix" => "Nix",
        "asm" | "s" => "Assembly",
        "glsl" | "vert" | "frag" | "wgsl" | "hlsl" | "metal" | "shader" => "Shaders",
        "gd" => "GDScript",
        "sh" | "bash" | "zsh" | "fish" => "Shell",
        "ps1" => "PowerShell",
        "sql" => "SQL",
        "graphql" | "gql" => "GraphQL",
        "proto" => "Protobuf",
        "tf" => "Terraform",
        "cmake" => "CMake",
        "md" | "mdx" | "markdown" => "Markdown",
        "tex" => "TeX",
        "txt" | "rst" => "Text",
        "json" | "jsonc" | "json5" => "JSON",
        "yaml" | "yml" => "YAML",
        "toml" => "TOML",
        "xml" | "plist" => "XML",
        "csv" | "tsv" => "CSV",
        "svg" => "SVG",
        _ => OTHER,
    }
}
