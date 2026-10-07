import { Footer } from "./sections/Footer";
import { Hero } from "./sections/Hero";
import { Nav } from "./sections/Nav";
import { Pillars } from "./sections/Pillars";
import { Roadmap } from "./sections/Roadmap";
import { Safety } from "./sections/Safety";
import { Soon } from "./sections/Soon";
import { Ways } from "./sections/Ways";
import { WorksWith } from "./sections/WorksWith";

export function App() {
  return (
    <>
      <Nav />
      <main>
        <Hero />
        <WorksWith />
        <Pillars />
        <Safety />
        <Ways />
        <Roadmap />
        <Soon />
      </main>
      <Footer />
    </>
  );
}
