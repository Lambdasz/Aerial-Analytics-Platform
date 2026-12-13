---
title: Lambdaz
short_description: Model weights and datasets for the Aerial Analytics Platform.
tags:
  - aerial-imagery
  - drone
  - rgb
  - vegetation
  - land-cover
  - tauri
  - rust
license: gpl-3.0
---

# Lambdaz on HuggingFace

Lambdaz hosts model weights and datasets for the **Aerial Analytics Platform** on HuggingFace. These assets power the RGB analysis plugins (land-cover classification, and more) and are downloaded on demand by the app.

<p align="center">
  <img src="https://huggingface.co/front/assets/huggingface_logo-noborder.svg" alt="HuggingFace" width="80">
</p>

[![GitHub Organization](https://img.shields.io/badge/GitHub-Lambdasz-8B0000?style=for-the-badge&logo=github&logoColor=white)](https://github.com/Lambdasz)
[![Aerial Analytics Platform](https://img.shields.io/badge/Aerial%20Analytics%20Platform-v2.10.0-D2691E?style=for-the-badge&logo=github&logoColor=white)](https://github.com/Lambdasz/Aerial-Analytics-Platform)
[![License: GPL-3.0](https://img.shields.io/badge/License-GPL--3.0-8B0000?style=for-the-badge&logo=opensourceinitiative&logoColor=white)](https://github.com/Lambdasz/Aerial-Analytics-Platform/blob/main/LICENSE.md)

## What we host

| Asset                                                     | Used by                                 | Link                                                                      |
| :-------------------------------------------------------- | :-------------------------------------- | :------------------------------------------------------------------------ |
| Land-cover model weights (`deeplabv3plus_resnet101.onnx`) | Module 8: RGB Land-Cover Classification | [repo](https://huggingface.co/lambdaz2404/aerial-landcover-deeplabv3plus) |

## How the app uses these assets

The Aerial Analytics Platform downloads model weights only after you confirm in the Plugin Manager. Files are verified by size and SHA-256, stored under `<app-data-dir>/plugin_assets/`, and passed to the plugin through `AAP_PLUGIN_ASSETS_DIR`.

## Links

- Organization: https://huggingface.co/lambdaz2404
- Platform repository: https://github.com/Lambdasz/Aerial-Analytics-Platform
- Plugins: https://github.com/orgs/Lambdasz/repositories?q=Aerial-Plugin

Copyright © 2026 Lambdaz. Licensed under GPL-3.0.
