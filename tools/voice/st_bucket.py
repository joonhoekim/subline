# st_bucket.py L -- Supertonic 3 vector_estimator / vocoder for HTP at latent length L (text length 256):
# static shapes, Erf -> tanh form, edge Pad -> Slice/Expand/Concat, const-key attention MatMul swapped.
import sys, onnx, onnxsim, numpy as np
from onnx import helper, numpy_helper, shape_inference
L = int(sys.argv[1]); T = 256
def noerf(m):
    g = m.graph; out = []
    g.initializer.extend([numpy_helper.from_array(np.array(1.1283792, np.float32), 'erf_c1'),
                          numpy_helper.from_array(np.array(0.100911, np.float32), 'erf_c3')])
    for k, n in enumerate(g.node):
        if n.op_type != 'Erf': out.append(n); continue
        u, y, p = n.input[0], n.output[0], f'erfx{k}_'
        out += [helper.make_node('Mul', [u, u], [p+'u2'], name=p+'0'), helper.make_node('Mul', [p+'u2', 'erf_c3'], [p+'a'], name=p+'1'),
                helper.make_node('Add', [p+'a', 'erf_c1'], [p+'b'], name=p+'2'), helper.make_node('Mul', [u, p+'b'], [p+'c'], name=p+'3'),
                helper.make_node('Tanh', [p+'c'], [y], name=p+'4')]
    del g.node[:]; g.node.extend(out); return m
def edgepad(m):
    m = shape_inference.infer_shapes(m); g = m.graph
    shp = {v.name: [d.dim_value for d in v.type.tensor_type.shape.dim] for v in list(g.value_info) + list(g.input)}
    init = {i.name: i for i in g.initializer}
    def const(name, arr):
        if name not in init: init[name] = numpy_helper.from_array(np.asarray(arr), name); g.initializer.append(init[name])
        return name
    out = []
    for k, n in enumerate(g.node):
        mode = next((x.s.decode() for x in n.attribute if x.name == 'mode'), 'constant')
        if n.op_type != 'Pad' or mode != 'edge': out.append(n); continue
        pads = numpy_helper.to_array(init[n.input[1]]); x = n.input[0]; s = shp[x]; r = len(s)
        lb, la = int(pads[r - 1]), int(pads[2 * r - 1]); p = f'epad{k}_'; parts = []
        if lb:
            out += [helper.make_node('Slice', [x, const('c0', np.array([0], np.int64)), const('c1', np.array([1], np.int64)), const('cax', np.array([r - 1], np.int64))], [p+'l'], name=p+'0'),
                    helper.make_node('Expand', [p+'l', const(p+'ls', np.array(s[:-1] + [lb], np.int64))], [p+'L'], name=p+'1')]
            parts.append(p+'L')
        parts.append(x)
        if la:
            out += [helper.make_node('Slice', [x, const(f'cs{s[-1]-1}', np.array([s[-1] - 1], np.int64)), const(f'cs{s[-1]}', np.array([s[-1]], np.int64)), const('cax', np.array([r - 1], np.int64))], [p+'r'], name=p+'2'),
                    helper.make_node('Expand', [p+'r', const(p+'rs', np.array(s[:-1] + [la], np.int64))], [p+'R'], name=p+'3')]
            parts.append(p+'R')
        out.append(helper.make_node('Concat', parts, [n.output[0]], axis=r - 1, name=p+'4'))
    del g.node[:]; g.node.extend(out); return m
def swapmm(m):
    g = m.graph; init = {i.name: i for i in g.initializer}; out = []
    for k, n in enumerate(g.node):
        if n.op_type == 'MatMul' and n.input[1] in init and n.input[0] not in init and '/attention/MatMul' in n.name:
            K = numpy_helper.to_array(init[n.input[1]]); kn = n.input[1] + '_T'
            if kn not in init: g.initializer.append(numpy_helper.from_array(np.swapaxes(K, -1, -2).copy(), kn)); init[kn] = 1
            p = f'mmT{k}_'
            out += [helper.make_node('Transpose', [n.input[0]], [p+'qt'], perm=[0, 1, 3, 2], name=p+'0'),
                    helper.make_node('MatMul', [kn, p+'qt'], [p+'st'], name=p+'1'),
                    helper.make_node('Transpose', [p+'st'], [n.output[0]], perm=[0, 1, 3, 2], name=p+'2')]
        else: out.append(n)
    del g.node[:]; g.node.extend(out); return m
ve, _ = onnxsim.simplify(onnx.load('vector_estimator.onnx'), overwrite_input_shapes={'noisy_latent': [1,144,L], 'text_emb': [1,256,T], 'style_ttl': [1,50,256],
    'latent_mask': [1,1,L], 'text_mask': [1,1,T], 'current_step': [1], 'total_step': [1]})
onnx.save(swapmm(edgepad(noerf(ve))), f'b/ve_L{L}.onnx')
voc, _ = onnxsim.simplify(onnx.load('vocoder.onnx'), overwrite_input_shapes={'latent': [1,144,L]})
onnx.save(edgepad(noerf(voc)), f'b/voc_L{L}.onnx')
print('L', L, 'ok')
