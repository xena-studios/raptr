// Links and navigation that stay on the machine they're on: inside another machine's
// screens, `/servers/$id/…` means `/m/$machine/servers/$id/…` (and the same for
// `/databases/…`). This computer's servers
// keep their addresses. Screens import these instead of the router's own.
import {
  Link as RouterLink,
  Navigate as RouterNavigate,
  useNavigate as useRouterNavigate,
} from "@tanstack/react-router";
import { type ReactNode, useCallback } from "react";
import { LOCAL, useMachine } from "./machine";

type Options = { to?: unknown; params?: unknown };

/** The addresses another machine has its own copy of, under /m/$machine. */
const MACHINE_ROUTES = ["/servers", "/databases"];

/** The same link or navigation, on `machine`. */
export function onMachine<T extends Options>(options: T, machine: string): T {
  if (
    machine === LOCAL ||
    typeof options.to !== "string" ||
    !MACHINE_ROUTES.some((p) => options.to === p || (options.to as string).startsWith(`${p}/`))
  )
    return options;
  const params = options.params;
  return {
    ...options,
    to: `/m/$machine${options.to}`,
    params:
      typeof params === "function"
        ? (prev: object) => ({ ...params(prev), machine })
        : { ...(typeof params === "object" ? params : {}), machine },
  };
}

/** The router's `<Link>`, on the screen's machine. */
export const Link = ((props: Options) => {
  const { id } = useMachine();
  const Any = RouterLink as unknown as (p: object) => ReactNode;
  return <Any {...onMachine(props, id)} />;
}) as unknown as typeof RouterLink;

/** The router's `<Navigate>`, on the screen's machine. */
export const Navigate = ((props: Options) => {
  const { id } = useMachine();
  const Any = RouterNavigate as unknown as (p: object) => ReactNode;
  return <Any {...onMachine(props, id)} />;
}) as unknown as typeof RouterNavigate;

/** The router's `useNavigate`, on the screen's machine. */
export const useNavigate = ((...args: unknown[]) => {
  const { id } = useMachine();
  const navigate = (useRouterNavigate as (...a: unknown[]) => (o: Options) => unknown)(...args);
  return useCallback((options: Options) => navigate(onMachine(options, id)), [navigate, id]);
}) as typeof useRouterNavigate;
