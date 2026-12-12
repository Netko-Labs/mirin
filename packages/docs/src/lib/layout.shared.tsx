import type { BaseLayoutProps } from "fumadocs-ui/layouts/shared";
import { KomeWordmark } from "@/components/kome";
import { repository } from "./shared";

export function baseOptions(): BaseLayoutProps {
  return {
    nav: {
      title: <KomeWordmark />,
    },
    githubUrl: repository,
  };
}
