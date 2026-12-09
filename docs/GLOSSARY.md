# Glossary

| Term | Meaning in Grid |
|---|---|
| **Balanced** | Three phases carry equal currents with 120° displacement; one complex voltage represents the bus. |
| **Breaker** | Simulated switch that opens/closes a line, transformer or generator in the network model. |
| **Bus** | Network node with a nominal voltage and a load-flow role. |
| **Contingency** | Removal of one element (N-1) followed by topology and load-flow checks. |
| **Damping (D)** | Load power change proportional to frequency deviation; expressed per unit on the system base. |
| **Dispatch** | Allocation of active power among online generators to meet demand at minimum quadratic cost. |
| **Droop (R)** | Governor proportional response: a per-unit frequency error changes output by `1/R` per unit on the generator rating. |
| **Frequency deviation (ω)** | `(f − f_nom)/f_nom`. |
| **H (inertia constant)** | Stored kinetic energy at rated speed divided by rated MVA, in seconds. |
| **Island** | Connected component of the in-service branch graph. An island without a slack reference cannot be solved. |
| **Lambda (λ)** | System incremental cost in economic dispatch, currency/MWh. |
| **Load flow** | Solution of AC power-balance equations for bus voltages and injections. |
| **N-1** | Study of all single-element outages. |
| **Per unit (pu)** | Quantity normalised by a base (MVA, kV, impedance, current or frequency). |
| **PV bus** | Bus with fixed active injection and voltage magnitude; reactive power is solved. |
| **PQ bus** | Bus with fixed active and reactive injections; voltage is solved. |
| **Q limit** | Generator reactive-power capability limit; enforcing it switches a PV bus to PQ. |
| **RoCoF** | Rate of change of frequency, Hz/s. |
| **Slack bus** | Angle reference with fixed voltage; balances active/reactive power. |
| **SSE** | Server-Sent Events: one-way text stream used to notify the browser of revisions. |
| **Status** | Explicit outcome of a solve or study (`converged`, `islanded`, `not_converged`, …). |
| **Y-bus** | Complex bus admittance matrix. |
| **ZIP load** | Voltage-dependent load with constant impedance/current/power components; not implemented. |
