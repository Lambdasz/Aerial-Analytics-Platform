// example.tsx

import { useMemo, type ReactNode } from "react";

import { useI18n, type I18n } from "../lib/i18n";

import { Area } from "../components/charts/area";
import { Bar } from "../components/charts/bar";
import { Donut } from "../components/charts/donut";
import { Line } from "../components/charts/line";
import { Pie } from "../components/charts/pie";
import { StackedBar } from "../components/charts/stacked-bar";
import { Stick } from "../components/charts/stick";
import { Wave } from "../components/charts/wave";

interface ExampleItem {
  readonly id: string;
  readonly title: string;
  readonly path: string;
  readonly preview: ReactNode;
  readonly wide?: boolean;
}

interface ExampleSection {
  readonly id: string;
  readonly title: string;
  readonly items: readonly ExampleItem[];
}

/** Twelve short month names in the UI language ("Jan" / "Jan", "May" / "Mei"). */
function monthNames(i18n: I18n): string[] {
  return Array.from({ length: 12 }, (_, month) =>
    i18n.formatDate(new Date(2026, month, 1), { month: "short" }),
  );
}

const FLIGHT_COUNTS = [12, 19, 14, 22, 28, 31, 26, 34, 29, 21, 17, 15];
const SITE_SCORES = [82, 64, 91, 47, 73, 58];

/** Sample chart data, in the UI language. */
function buildSections(i18n: I18n): readonly ExampleSection[] {
  const { t } = i18n;
  const months = monthNames(i18n);
  const landCover = [
    { label: t("shell.examples.forest"), value: 4200 },
    { label: t("shell.examples.cropland"), value: 3100 },
    { label: t("shell.examples.water"), value: 1800 },
    { label: t("shell.examples.urban"), value: 1250 },
    { label: t("shell.examples.barren"), value: 650 },
  ];
  const flights = FLIGHT_COUNTS.map((value, index) => ({ label: months[index], value }));
  const sites = SITE_SCORES.map((value, index) => ({
    label: t("shell.examples.site", { name: String.fromCharCode(65 + index) }),
    value,
  }));
  const pipeline = {
    labels: months.slice(0, 6),
    series: [
      { name: t("shell.examples.processed"), values: [120, 150, 170, 140, 190, 210] },
      { name: t("shell.examples.queued"), values: [40, 30, 55, 45, 35, 50] },
      { name: t("shell.examples.failed"), values: [8, 12, 6, 10, 5, 7] },
    ],
  };
  const ndvi = {
    labels: months,
    series: [
      {
        name: t("shell.examples.zone", { name: "A" }),
        values: [0.31, 0.34, 0.42, 0.55, 0.68, 0.74, 0.78, 0.72, 0.6, 0.48, 0.38, 0.33],
      },
      {
        name: t("shell.examples.zone", { name: "B" }),
        values: [0.22, 0.25, 0.3, 0.41, 0.52, 0.6, 0.64, 0.58, 0.47, 0.36, 0.28, 0.24],
      },
    ],
  };
  const coverage = {
    labels: months,
    series: [
      {
        name: t("shell.examples.captured"),
        values: [210, 260, 320, 410, 520, 610, 640, 600, 520, 430, 330, 260],
      },
      {
        name: t("shell.examples.processed"),
        values: [150, 210, 270, 360, 450, 540, 590, 550, 470, 380, 280, 220],
      },
    ],
  };

  return [
    {
      id: "charts",
      title: t("shell.examples.charts"),
      items: [
        {
          id: "pie",
          title: t("shell.examples.pie"),
          path: "src/components/charts/pie.tsx",
          preview: <Pie slices={landCover} />,
        },
        {
          id: "donut",
          title: t("shell.examples.donut"),
          path: "src/components/charts/donut.tsx",
          preview: <Donut slices={landCover} />,
        },
        {
          id: "bar",
          title: t("shell.examples.bar"),
          path: "src/components/charts/bar.tsx",
          preview: <Bar data={flights} />,
        },
        {
          id: "stacked-bar",
          title: t("shell.examples.stackedBar"),
          path: "src/components/charts/stacked-bar.tsx",
          preview: <StackedBar labels={pipeline.labels} series={pipeline.series} />,
        },
        {
          id: "stick",
          title: t("shell.examples.stick"),
          path: "src/components/charts/stick.tsx",
          preview: <Stick data={sites} />,
        },
        {
          id: "line",
          title: t("shell.examples.line"),
          path: "src/components/charts/line.tsx",
          preview: <Line labels={ndvi.labels} series={ndvi.series} />,
        },
        {
          id: "wave",
          title: t("shell.examples.wave"),
          path: "src/components/charts/wave.tsx",
          preview: <Wave labels={ndvi.labels} series={ndvi.series} />,
          wide: true,
        },
        {
          id: "area",
          title: t("shell.examples.area"),
          path: "src/components/charts/area.tsx",
          preview: <Area labels={coverage.labels} series={coverage.series} />,
          wide: true,
        },
      ],
    },
  ];
}

export function Example() {
  const i18n = useI18n();
  const sections = useMemo(() => buildSections(i18n), [i18n]);
  return (
    <div className="example">
      <h1 className="example_title">{i18n.t("shell.module.examples")}</h1>
      {sections.map((section) => (
        <section key={section.id} className="example_section">
          <h2 className="example_section-title">{section.title}</h2>
          <div className="example_grid">
            {section.items.map((item) => (
              <article
                key={item.id}
                className={`example_card${item.wide ? " example_card--wide" : ""}`}
              >
                <header className="example_card-header">
                  <span className="example_card-title">{item.title}</span>
                  <code className="example_card-path">{item.path}</code>
                </header>
                <div className="example_card-body">{item.preview}</div>
              </article>
            ))}
          </div>
        </section>
      ))}
    </div>
  );
}
