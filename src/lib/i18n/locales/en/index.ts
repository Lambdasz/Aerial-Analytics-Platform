import { common } from "./common";
import { errors } from "./errors";
import { m01 } from "./m01";
import { m03 } from "./m03";
import { m07 } from "./m07";
import { m09 } from "./m09";
import { m10 } from "./m10";
import { m11 } from "./m11";
import { plugins } from "./plugins";
import { shell } from "./shell";
import { tasks } from "./tasks";

export const en = {
  ...common,
  ...errors,
  ...shell,
  ...tasks,
  ...m01,
  ...plugins,
  ...m03,
  ...m07,
  ...m09,
  ...m10,
  ...m11,
};

export type EnglishKey = Extract<keyof typeof en, string>;
