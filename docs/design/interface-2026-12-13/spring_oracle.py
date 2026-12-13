# SPDX-License-Identifier: MPL-2.0
# Independent oracle for neo-atrium's spring: exp(A*dt) by Taylor series in
# 60-digit decimals (not the closed form the Rust uses), then integer steps.
from decimal import Decimal as D, getcontext
getcontext().prec = 60
PI = D("3.14159265358979323846264338327950288419716939937510582097494")
def sqrt(x): return x.sqrt()
def spec(duration_ms, bounce_permille):
    T = D(duration_ms) / D(1000)
    k = 4 * PI * PI / (T * T)
    b = D(bounce_permille) / D(1000)
    zeta = (1 - b) if b > 0 else (1 / (b + 1))
    c = zeta * 2 * sqrt(k)
    return k, c
def expm(k, c, dt):
    # A = [[0,1],[-k,-c]]; exp(A dt) = sum (A dt)^n / n!
    A = [[D(0), dt], [-k * dt, -c * dt]]
    R = [[D(1), D(0)], [D(0), D(1)]]
    P = [[D(1), D(0)], [D(0), D(1)]]
    for n in range(1, 80):
        P = [[(P[i][0]*A[0][j] + P[i][1]*A[1][j]) / n for j in range(2)] for i in range(2)]
        R = [[R[i][j] + P[i][j] for j in range(2)] for i in range(2)]
    return R  # [[x1, x2],[v1, v2]] with v in per-second
def q30(x): 
    y = x * (1 << 30)
    return int(y.to_integral_value(rounding="ROUND_HALF_EVEN"))
def frame_matrix(duration_ms, bounce_permille):
    k, c = spec(duration_ms, bounce_permille)
    dt = D(1) / D(60)
    R = expm(k, c, dt)
    # per-frame velocity u = v*dt
    return [q30(R[0][0]), q30(R[0][1] / dt), q30(R[1][0] * dt), q30(R[1][1])]
def step(m, x, u):
    h = 1 << 29
    return ((m[0]*x + m[1]*u + h) >> 30, (m[2]*x + m[3]*u + h) >> 30)
for name, d, b in [("SNAPPY", 300, 0), ("BLOOM", 450, 150), ("GENTLE", 600, 0), ("OVER", 400, -300)]:
    m = frame_matrix(d, b)
    print(name, m)
    x, u, traj = 100 * 256, 0, []
    for _ in range(12):
        x, u = step(m, x, u)
        traj.append((x, u))
    print("  traj", traj)
