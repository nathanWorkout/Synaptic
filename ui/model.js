// THREE vient de three.min.js (chargé en local dans index.html).

const scene = new THREE.Scene();

// camera
const camera = new THREE.PerspectiveCamera(
    75,
    window.innerWidth / window.innerHeight,
    0.1,
    1000
);

window.addEventListener('resize', () => {
    camera.aspect = window.innerWidth / window.innerHeight;
    camera.updateProjectionMatrix();

    renderer.setSize(window.innerWidth, window.innerHeight);
    renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
});

// renderer
const renderer = new THREE.WebGLRenderer({
    antialias: true,
    alpha: true
});
renderer.setSize(window.innerWidth, window.innerHeight);
renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
renderer.domElement.style.position = 'fixed';
renderer.domElement.style.top = '0';
renderer.domElement.style.left = '0';
renderer.domElement.style.zIndex = '0';
document.body.appendChild(renderer.domElement);

// debug
// const axesHelper = new THREE.AxesHelper(5);
// scene.add(axesHelper);

let time = 0;
function camera_move() {
    time += 0.005;
    camera.position.x = Math.sin(time) * 8;
    camera.position.z = Math.cos(time) * 10;
    camera.position.y = Math.sin(time) * 8;
    camera.lookAt(0, 0, 0);
}

// mesh
const count = 400;
const distance = 10;
const points = new Float32Array(count * 3);

for (let i = 0; i < count; i++) {
    points[i * 3]     = THREE.MathUtils.randFloatSpread(distance * 2);
    points[i * 3 + 1] = THREE.MathUtils.randFloatSpread(distance * 2); 
    points[i * 3 + 2] = THREE.MathUtils.randFloatSpread(distance * 2);
}

// Texture
const texture_loader = new THREE.TextureLoader;
const points_texture = texture_loader.load('disc.png');


function pointsMesh() {
    const geometry = new THREE.BufferGeometry();
    geometry.setAttribute('position', new THREE.Float32BufferAttribute(points, 3));
    const pointsmaterial = new THREE.PointsMaterial({
        color: 0x0066cc,
        size: 0.06,
        opacity: 0.85,
        map: points_texture,
        alphaTest: 0.01,
        transparent: true
    });
    const pointsObject = new THREE.Points(geometry, pointsmaterial);
    scene.add(pointsObject);
}
pointsMesh();

function animate() {
    requestAnimationFrame(animate);
    if (document.hidden || window.synapticHidden) return; // fenêtre cachée : on ne dessine rien

    camera_move();

    renderer.render(scene, camera);
}
animate();