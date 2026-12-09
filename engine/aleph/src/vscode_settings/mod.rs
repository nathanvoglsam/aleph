//
//
// This file is a part of Aleph
//
// https://github.com/nathanvoglsam/aleph
//
// MIT License
//
// Copyright (c) 2020 Aleph Engine
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.
//

use aleph_alloc::blink_alloc::Blink;
use serde::{Deserialize, Serialize};

use crate::project::AlephProject;
use crate::shader_system::ShaderSubproject;
use crate::utils::dunce_utf8;

#[derive(Deserialize, Serialize, Debug)]
pub struct CodeWorkspace {
    pub folders: Vec<WorkspaceFolder>,
    pub settings: StandardSettings,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub launch: Option<LaunchSettings>,
}

impl CodeWorkspace {
    pub fn from_project(project: &AlephProject) -> anyhow::Result<Self> {
        let path = project.project_root();
        let path = dunce_utf8::simplified(path).to_path_buf().into_string();
        let folders = vec![WorkspaceFolder { path }];

        let out = Self {
            folders,
            settings: StandardSettings::from_project(project)?,
            launch: Some(LaunchSettings::from_project(project)?),
        };
        Ok(out)
    }
}

#[derive(Deserialize, Serialize, Debug)]
pub struct WorkspaceFolder {
    pub path: String,
}

#[derive(Deserialize, Serialize, Debug)]
pub struct StandardSettings {
    /// Tell the cmake plugin to shut up, we're a rust project (this will always be false)
    #[serde(rename = "cmake.configureOnOpen")]
    pub cmake_configure_on_open: bool,

    /// Path to slangd so the slang plugin has a language server that matches the compiler we use
    #[serde(rename = "slang.slangdLocation")]
    pub slang_slangd_location: String,

    /// List of include directories that slangd will search in as include roots. Always false
    #[serde(rename = "slang.additionalSearchPaths")]
    pub slang_additional_search_paths: Vec<String>,

    /// Tells the slang plugin _not_ to search in all directories so we get correct import
    /// resolutions
    #[serde(rename = "slang.searchInAllWorkspaceDirectories")]
    pub slang_search_in_all_workspace_directories: bool,

    /// Setting that forces rust-analyzer to use a separate target dir. Always set to true.
    #[serde(rename = "rust-analyzer.cargo.targetDir")]
    pub rust_analyzer_cargo_target_dir: bool,
}

impl StandardSettings {
    pub fn from_project(project: &AlephProject) -> anyhow::Result<Self> {
        let arena = Blink::new();
        let shaders_ctx = ShaderSubproject::load(&arena, project)?;

        let slangd_exe = project.slang_path().parent().unwrap().join("slangd");
        let slangd_exe = dunce_utf8::simplified(&slangd_exe)
            .to_path_buf()
            .into_string();

        let mut slang_search_paths = Vec::new();
        for shader_crate in shaders_ctx.crates {
            for shader_module in shader_crate.modules {
                let include_dir = dunce_utf8::simplified(shader_module.meta.include_dir)
                    .to_path_buf()
                    .into_string();
                slang_search_paths.push(include_dir);
            }
        }

        let out = Self {
            cmake_configure_on_open: false,
            slang_slangd_location: slangd_exe,
            slang_additional_search_paths: slang_search_paths,
            slang_search_in_all_workspace_directories: false,
            rust_analyzer_cargo_target_dir: true,
        };
        Ok(out)
    }
}

#[derive(Deserialize, Serialize, Debug)]
pub struct LaunchSettings {
    pub version: String,
    pub configurations: Vec<LaunchConfiguration>,
}

impl LaunchSettings {
    fn from_project(project: &AlephProject) -> anyhow::Result<Self> {
        let mut config = Self::default();
        let (game_crate, _) = project.get_game_crate_and_target()?;

        let crate_name = game_crate.name.as_str();

        config.configurations.push(make_rust_launch_config(
            project,
            crate_name,
            Some("dev"),
            false,
        ));
        config.configurations.push(make_rust_launch_config(
            project,
            crate_name,
            Some("release"),
            false,
        ));
        config.configurations.push(make_rust_launch_config(
            project,
            crate_name,
            Some("retail"),
            true,
        ));
        Ok(config)
    }
}

impl Default for LaunchSettings {
    fn default() -> Self {
        Self {
            version: "0.2.0".to_string(),
            configurations: Vec::new(),
        }
    }
}

#[derive(Deserialize, Serialize, Debug)]
pub struct LaunchConfiguration {
    pub name: String,

    pub r#type: String,

    pub request: String,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub cargo: Option<CargoLaunchConfiguration>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
}

#[derive(Deserialize, Serialize, Debug)]
pub struct CargoLaunchConfiguration {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub args: Option<Vec<String>>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
}

pub fn make_rust_launch_config(
    project: &AlephProject,
    crate_name: &str,
    profile: Option<&str>,
    no_default_features: bool,
) -> LaunchConfiguration {
    let name = match profile {
        Some(profile) => format!("Run {} ({})", crate_name, profile),
        None => format!("Run {}", crate_name),
    };
    LaunchConfiguration {
        name,
        r#type: "lldb".to_string(),
        request: "launch".to_string(),
        cargo: Some(make_rust_binary_launch_config(
            project,
            crate_name,
            profile,
            no_default_features,
        )),
        cwd: Some(project.project_root().to_string()),
    }
}

pub fn make_rust_binary_launch_config(
    project: &AlephProject,
    crate_name: &str,
    profile: Option<&str>,
    no_default_features: bool,
) -> CargoLaunchConfiguration {
    let mut args = vec![
        "run".to_string(),
        "--package".to_string(),
        crate_name.to_string(),
    ];
    if let Some(profile) = profile {
        args.push("--profile".to_string());
        args.push(profile.to_string());
    }
    if no_default_features {
        args.push("--no-default-features".to_string());
    }

    CargoLaunchConfiguration {
        args: Some(args),
        cwd: Some(project.project_root().to_string()),
    }
}
