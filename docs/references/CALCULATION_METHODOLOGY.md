# Module 7 — Mathematical & Calculation Methodology

Every mathematical formula, image preprocessing step, geospatial conversion, and statistical metric in **Module 7 (Tree Detection & Counting)** is documented below with exact equations, inputs, outputs, units, assumptions, and verified **2020–2024** open-access references stored in `docs/references/`.

---

## 1. CLAHE Illumination Normalization in CIE $L^*a^*b^*$

- **Implementation**: `plugins/tree_detection/src/imaging.rs` (`enhance_contrast`, `clahe`, `srgb_to_lab`, `lab_to_srgb`)
- **Reference**: **Pugh et al. (2024)**, _Yield prediction in a peanut breeding program using remote sensing data and machine learning algorithms_, Frontiers in Plant Science, 15, 1339864, https://doi.org/10.3389/fpls.2024.1339864 (`docs/references/pugh_2024_uav_rgb_clahe_exg_canopy.pdf`).

### Formulation

1. Convert each sRGB pixel $(R, G, B) \in [0, 255]^3$ via inverse gamma linearization to CIE XYZ (D65 illuminant) and then to perceptual CIE $L^*a^*b^*$, where $L^* \in [0, 100]$.
2. Quantize lightness to 8-bit $L_8 = \text{round}(2.55 \cdot L^*) \in [0, 255]$ while leaving chromaticity channels $(a^*, b^*)$ untouched.
3. Partition the image into an $8 \times 8$ tile grid. In each tile with $N_t$ pixels, build a 256-bin histogram $h[b]$, clip bins exceeding the limit $C = \max\!\left(1, \left\lfloor 2.0 \cdot \frac{N_t}{256} \right\rfloor\right)$, and redistribute excess counts uniformly across all 256 bins.
4. Compute the cumulative distribution function (CDF) lookup table per tile and bilinearly interpolate between the four surrounding tile centers for each pixel.
5. Reconstruct RGB from $(L^*_{\text{eq}}, a^*, b^*)$. All per-pixel color conversions and tile LUT evaluations execute in parallel via Rayon without mutating the source image.

- **Inputs**: Original RGB image (`u8`, $W \times H \times 3$).
- **Outputs**: Contrast-normalized RGB image (`u8`, $W \times H \times 3$).
- **Assumptions**: Enhances shadowed/hazy foliage for DeepForest inference only; canopy color plausibility checks always read the original unenhanced pixels.

---

## 2. Multi-Scale TTA, IoU NMS, and Containment Suppression

- **Implementation**: `plugins/tree_detection/src/detection.rs` (`detect_trees`, `nms`, `iou`, `drop_contained_boxes`) and `plugins/tree_detection/bridge/inference_engine.py` (`_predict_tiled`)
- **References**:
  - **Weinstein et al. (2020)**, _DeepForest_, https://doi.org/10.1111/2041-210X.13472 (`weinstein_2020_deepforest_python_package.pdf`)
  - **Zheng et al. (2021)**, _Enhancing Geometric Factors in Model Learning and Inference for Object Detection and Instance Segmentation_, arXiv:2005.03572 (`zheng_2021_iou_nms_geometric_object_detection.pdf`)
  - **Solovyev et al. (2021)**, _Weighted boxes fusion: Ensembling boxes from different object detection models_, Image and Vision Computing, 107, 104117 (`solovyev_2021_weighted_boxes_fusion.pdf`)

### Formulation

For two axis-aligned bounding boxes $A = (x_{1a}, y_{1a}, x_{2a}, y_{2a})$ and $B = (x_{1b}, y_{1b}, x_{2b}, y_{2b})$ in pixel coordinates:

$$\text{Area}(A) = \max(0, x_{2a} - x_{1a}) \cdot \max(0, y_{2a} - y_{1a})$$

$$\text{Intersection}(A, B) = \max(0, \min(x_{2a}, x_{2b}) - \max(x_{1a}, x_{1b})) \cdot \max(0, \min(y_{2a}, y_{2b}) - \max(y_{1a}, y_{1b}))$$

$$\text{IoU}(A, B) = \frac{\text{Intersection}(A, B)}{\text{Area}(A) + \text{Area}(B) - \text{Intersection}(A, B)}$$

1. **Multi-view Test-Time Augmentation (TTA)**: Generates original, CLAHE-enhanced, horizontally flipped, and pyramid-scaled views (chosen from image GSD and dimensions), maps predicted boxes back to photo pixel space, and applies greedy confidence-ordered NMS discarding boxes with $\text{IoU} > \tau_{\text{IoU}}$ (default `0.35`).
2. **Containment suppression**: Discards a smaller box $S$ when $\frac{\text{Intersection}(S, L)}{\text{Area}(S)} \ge 0.60$ inside a larger kept box $L$ (prevents double-counting a single branch cluster as a separate tree).

- **Inputs**: Raw candidate boxes `(x_min, y_min, x_max, y_max, score)` (px, dimensionless confidence in $[0, 1]$).
- **Outputs**: Deduplicated tree detections (`Vec<Detection>`).

---

## 3. RGB Canopy Plausibility (ExG, HSV, and Laplacian Texture)

- **Implementation**: `plugins/tree_detection/src/canopy.rs` (`is_plausible_canopy`)
- **References**:
  - **Pugh et al. (2024)**, Frontiers in Plant Science, 15, 1339864 (`pugh_2024_uav_rgb_clahe_exg_canopy.pdf`)
  - **Gan, Wang & Iio (2023)**, _Remote Sensing_, 15(3), 778 (`gan_2023_uav_rgb_deepforest_tree_crown.pdf`)

### Formulation

Evaluated in parallel via Rayon over the **unenhanced** original RGB pixels inside each candidate box:

1. **Excess Green Index (ExG)**:
   $$\text{ExG} = 2G - R - B$$
   A pixel is classified as green canopy when OpenCV-scaled Hue $H \in [24, 96]$, Saturation $S \ge 25$, Value $V \ge 25$, and $\text{ExG} > 12$.
2. **Discrete 4-neighbor Laplacian texture variance** on grayscale intensity $I$:
   $$\nabla^2 I(x, y) = I(x-1, y) + I(x+1, y) + I(x, y-1) + I(x, y+1) - 4 I(x, y)$$
   $$\sigma^2_{\text{tex}} = \text{Var}(\nabla^2 I)$$
3. **Rejection criteria**: Rejects degenerate slivers (aspect ratio $> 2.4$), bright rooftops (mean brightness $> 178$), blue/red artificial objects, smooth flat turf ($\sigma^2_{\text{tex}} < 85$ with uniform high brightness), and featureless cast shadows, while preserving textured dry/dormant crowns via separate dry-canopy thresholds.

- **Inputs**: Unenhanced `RgbImage`, candidate `BBox`, confidence score.
- **Outputs**: Boolean plausibility predicate.

---

## 4. Nadir GSD and Direct WGS84 Georeferencing

- **Implementation**: `plugins/tree_detection/src/location.rs` (`pixel_to_geo`, `geo_to_pixel`, `locate`) and `src-tauri/src/modules/module_07/review_core.rs` (`geo_to_pixel`, `bbox_from_geo_and_area`)
- **Reference**: **Liu et al. (2022)**, _Accuracy Assessment of a UAV Direct Georeferencing Method and Impact of the Configuration of Ground Control Points_, Drones, 6(2), 30, https://doi.org/10.3390/drones6020030 (`docs/references/liu_2022_uav_direct_georeferencing_gsd.pdf`).

### Formulation

1. **Ground Sampling Distance (GSD)** when derived from camera optics:
   $$\text{GSD} = \frac{H \cdot W_{\text{sensor}}}{f \cdot W_{\text{px}}} \quad [\text{m/px}]$$
   where $H$ is flight altitude AGL (m), $W_{\text{sensor}}$ is physical sensor width (mm), $f$ is focal length (mm), and $W_{\text{px}}$ is image width (px). When an explicit `gsd_m` parameter or orthomosaic bounds are provided, that value takes precedence.
2. **Pixel-to-WGS84 projection (`EPSG:4326`)**:
   Given image center $(\phi_0, \lambda_0)$ in degrees, dimensions $(W_{\text{px}}, H_{\text{px}})$, GSD $g$ (m/px), and clockwise heading rotation $\theta$ (rad):
   $$\Delta x_m = \left(x - \frac{W_{\text{px}}}{2}\right) \cdot g, \qquad \Delta y_m = \left(\frac{H_{\text{px}}}{2} - y\right) \cdot g$$
   $$E = \Delta x_m \cos\theta + \Delta y_m \sin\theta, \qquad N = -\Delta x_m \sin\theta + \Delta y_m \cos\theta$$
   $$\phi = \phi_0 + \frac{N}{111{,}320}, \qquad \lambda = \lambda_0 + \frac{E}{111{,}320 \cdot \cos\phi_0}$$
3. **Crown ground area**:
   $$A_{\text{crown}} = (x_{\max} - x_{\min}) \cdot (y_{\max} - y_{\min}) \cdot g^2 \quad [\text{m}^2]$$
4. **Inverse mapping for manual GUI additions**:
   Given a user-clicked WGS84 coordinate $(\phi, \lambda)$ and crown area $A_{\text{crown}}$, `geo_to_pixel` inverts the rotation and translation to recover $(x, y)$, and places a square bounding box of side $s_{\text{px}} = \frac{\sqrt{A_{\text{crown}}}}{g}$ centered at $(x, y)$.

- **Units**: Coordinates in decimal degrees (`EPSG:4326`); GSD in $\text{m/px}$; crown area in $\text{m}^2$.
- **Assumptions**: Local tangent-plane nadir approximation valid over single UAV frames (~100–500 m footprint) over moderate terrain relief (**Liu et al., 2022**).

---

## 5. Point-in-Polygon and Area Calculation

- **Implementation**: `plugins/tree_detection/src/geometry.rs` (`contains`, `ring_contains`, `ring_area_m2`, `polygon_area_m2`)
- **References**: **Liu et al. (2022)** (`liu_2022_uav_direct_georeferencing_gsd.pdf`); **Gan, Wang & Iio (2023)** (`gan_2023_uav_rgb_deepforest_tree_crown.pdf`).

### Formulation

1. **Even–Odd Ray Casting (Feature 5 — Area-Based Tree Counting)**:
   A tree center $(\lambda_p, \phi_p)$ is inside a GeoJSON polygon if it lies inside (or on the boundary of) the exterior ring and outside all interior hole rings. For each ring edge $(v_i, v_j)$, toggle membership whenever the horizontal ray from $(\lambda_p, \phi_p)$ crosses the segment strictly across latitude $\phi_p$ to the east of $\lambda_p$.
2. **Local Equirectangular Shoelace Area**:
   Project ring vertices $(\lambda_i, \phi_i)$ into local meters using mean Earth radius $R = 6{,}371{,}008.8\text{ m}$ and mean ring latitude $\bar{\phi}$:
   $$x_i = R \cdot \text{rad}(\lambda_i) \cdot \cos\bar{\phi}, \qquad y_i = R \cdot \text{rad}(\phi_i)$$
   $$A_{\text{ring}} = \frac{1}{2} \left| \sum_{i=0}^{n-1} (x_i y_{i+1} - x_{i+1} y_i) \right| \quad [\text{m}^2]$$
   For polygons with holes: $A_{\text{polygon}} = \max\!\left(0, A_{\text{exterior}} - \sum_k A_{\text{hole}, k}\right)$.
   When no AOI polygon is supplied, the analysis area is the full image ground footprint $A_{\text{image}} = (W_{\text{px}} \cdot g) \cdot (H_{\text{px}} \cdot g)$.

---

## 6. Tree Counting, Confidence Filtering, and Tree Density

- **Implementation**:
  - `plugins/tree_detection/src/analysis.rs` (`count_trees`, `filter_by_confidence`, `calculate_tree_density`)
  - `src-tauri/src/modules/module_07/review_core.rs` (`calculate_tree_density`, `apply_gui_review`)
  - `src/modules/module-07/treeDetectionLogic.ts` (`calculateTreeDensity`, `computeDraftMetrics`)
- **References**:
  - **Weinstein et al. (2020)** (`weinstein_2020_deepforest_python_package.pdf`)
  - **Gan, Wang & Iio (2023)**, _Remote Sensing_, 15(3), 778 (`gan_2023_uav_rgb_deepforest_tree_crown.pdf`)
  - **Zheng et al. (2023)**, arXiv:2310.13481 (`zheng_2023_itcd_optical_remote_sensing_review.pdf`)

### Formulation (Preserved Exactly Across Plugin, Core Backend, and Frontend)

1. **Confidence filtering (Feature 3)**:
   $$\mathcal{D}_{\text{kept}} = \{ d \in \mathcal{D} \mid c_d \ge \tau_{\text{conf}} \}, \qquad \tau_{\text{conf}} \in [0, 1]$$
2. **Tree count & mean confidence (Feature 2)**:
   $$N = |\mathcal{D}_{\text{kept}}|, \qquad \bar{c} = \begin{cases} 0 & \text{if } N = 0 \\ \frac{1}{N} \sum_{d \in \mathcal{D}_{\text{kept}}} c_d & \text{if } N > 0 \end{cases}$$
3. **Stand Tree Density (Feature 6)**:
   For a strictly positive analysis area $A_{\text{m}^2} > 0$:
   $$\rho_{\text{per\_m2}} = \frac{N}{A_{\text{m}^2}} \quad [\text{trees/m}^2]$$
   $$\rho_{\text{per\_ha}} = \frac{N}{A_{\text{m}^2}} \times 10{,}000 \quad [\text{trees/ha}]$$
   (since $1\text{ hectare} = 10{,}000\text{ m}^2$).

- **Inputs**: Verified tree count $N \in \mathbb{Z}_{\ge 0}$, analysis area $A_{\text{m}^2} > 0$ ($\text{m}^2$), unit $\in \{\text{per\_ha}, \text{per\_m2}\}$.
- **Outputs**: Stand tree density $\rho$ in `trees/ha` or `trees/m²`.
- **Consistency guarantee**: Whenever a user removes false positives, edits detections, or adds missed crowns in the Module 7 GUI (Feature 7), the exact same formula recalculates `density_value` live in the UI and persists the identical recalculated value into `plugin_output.json`, `tree_points.geojson`, SQLite (`plugin_image_result`), Map Explorer layers, and GeoJSON/JSON/CSV exports.

---

## 7. Spatial Density Grid Aggregation

- **Implementation**: `src/modules/module-07/treeDetectionLogic.ts` (`buildDensityGrid`)
- **References**: **Gan, Wang & Iio (2023)** (`gan_2023_uav_rgb_deepforest_tree_crown.pdf`); **Zheng et al. (2023)** (`zheng_2023_itcd_optical_remote_sensing_review.pdf`).

### Formulation

To visualize local spatial clustering of verified trees on the interactive Leaflet map without inventing geographic data:

1. Subdivide the analyzed image's real WGS84 bounding box $[\lambda_{\min}, \phi_{\min}, \lambda_{\max}, \phi_{\max}]$ into a $G \times G$ regular grid (default $4 \times 4$).
2. Compute each cell's ground area $A_{\text{cell}} = \Delta\phi \cdot 111{,}320 \cdot \Delta\lambda \cdot 111{,}320 \cdot \cos\bar{\phi}$ ($\text{m}^2$).
3. Count active (non-removed) detections falling inside each cell ($n_{r,c}$) and compute cell density $\rho_{r,c} = \frac{n_{r,c}}{A_{\text{cell}}} \times 10{,}000$ (`trees/ha`) and normalized display intensity $n_{r,c} / \max(n)$.
4. Render only non-empty cells (`count > 0`) as translucent choropleth rectangles with sticky tooltips reporting exact cell count, density, and ground area.
