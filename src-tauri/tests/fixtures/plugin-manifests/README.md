# Plugin manifest fixtures

Copies of the `plugin.yaml` of the plugins published from their own repositories:

| Folder                          | Source                                                                                                 |
| ------------------------------- | ------------------------------------------------------------------------------------------------------ |
| `rgb-vegetation-detection`      | [Aerial-Plugin-RGB-Vegetation-Detection](https://github.com/Lambdasz/Aerial-Plugin-RGB-Vegetation-Detection) |
| `vegetation_coverage_analytics` | [Aerial-Plugin-Vegetation-Coverage-Analytics](https://github.com/Lambdasz/Aerial-Plugin-Vegetation-Coverage-Analytics) |
| `template`                      | [Aerial-Plugin-Template](https://github.com/Lambdasz/Aerial-Plugin-Template)                           |

The core's tests read them to check that the published manifests still pass the manifest
validator and use only the layer types in `schemas/plugin.schema.yaml`, and to register Modules
4 and 5 in the Module 10 integration test. Copy a plugin's `plugin.yaml` here again when its
contract changes.
